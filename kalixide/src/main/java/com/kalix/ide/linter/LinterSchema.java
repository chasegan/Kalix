package com.kalix.ide.linter;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.kalix.ide.linter.model.ValidationRule;
import com.kalix.ide.linter.parsing.IniSyntax;
import com.kalix.ide.linter.schema.DataType;
import com.kalix.ide.linter.schema.NodeTypeDefinition;
import com.kalix.ide.linter.schema.ParameterDefinition;
import com.kalix.ide.linter.schema.SectionDefinition;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * Loads and manages the linter schema for validating Kalix model files.
 * Supports loading from embedded resources or external files.
 */
public class LinterSchema {

    private static final Logger logger = LoggerFactory.getLogger(LinterSchema.class);
    private static final String DEFAULT_SCHEMA_RESOURCE = "/linter/kalix-model-schema.json";

    private final ObjectMapper objectMapper = new ObjectMapper();
    private JsonNode schemaRoot;
    private final Map<String, ValidationRule> validationRules = new HashMap<>();
    private final Map<String, NodeTypeDefinition> nodeTypes = new HashMap<>();
    private final Map<String, DataType> dataTypes = new HashMap<>();
    private final Map<String, SectionDefinition> sections = new HashMap<>();
    private String version;

    // Unmodifiable views handed out by the getters. The maps are populated once
    // at load and never mutated afterwards; per-call defensive copies were pure
    // allocation churn on the validation hot path.
    private final Map<String, ValidationRule> validationRulesView = Collections.unmodifiableMap(validationRules);
    private final Map<String, NodeTypeDefinition> nodeTypesView = Collections.unmodifiableMap(nodeTypes);
    private final Map<String, DataType> dataTypesView = Collections.unmodifiableMap(dataTypes);
    private final Map<String, SectionDefinition> sectionsView = Collections.unmodifiableMap(sections);

    /**
     * Load schema from embedded resource.
     */
    public static LinterSchema loadDefault() {
        LinterSchema schema = new LinterSchema();
        try {
            schema.loadFromResource(DEFAULT_SCHEMA_RESOURCE);
            return schema;
        } catch (Exception e) {
            logger.error("Failed to load default schema", e);
            throw new RuntimeException("Failed to load default linter schema", e);
        }
    }

    /**
     * Load schema from external file path.
     */
    public static LinterSchema loadFromFile(Path schemaPath) {
        LinterSchema schema = new LinterSchema();
        try {
            String content = Files.readString(schemaPath);
            schema.loadFromJson(content);
            return schema;
        } catch (Exception e) {
            logger.error("Failed to load schema from file: " + schemaPath, e);
            throw new RuntimeException("Failed to load schema from: " + schemaPath, e);
        }
    }

    private void loadFromResource(String resourcePath) throws Exception {
        try (InputStream stream = getClass().getResourceAsStream(resourcePath)) {
            if (stream == null) {
                throw new RuntimeException("Schema resource not found: " + resourcePath);
            }
            String content = new String(stream.readAllBytes());
            loadFromJson(content);
        }
    }

    private void loadFromJson(String jsonContent) throws Exception {
        schemaRoot = objectMapper.readTree(jsonContent);

        // Parse version
        version = schemaRoot.path("version").asText("unknown");

        // Parse sections
        parseSections();

        // Parse validation rules
        parseValidationRules();

        // Parse node types
        parseNodeTypes();

        // Parse data types
        parseDataTypes();
    }

    private void parseSections() {
        JsonNode sectionsNode = schemaRoot.path("sections");
        if (sectionsNode.isMissingNode()) return;

        Iterator<Map.Entry<String, JsonNode>> fields = sectionsNode.fields();
        while (fields.hasNext()) {
            Map.Entry<String, JsonNode> entry = fields.next();
            String sectionName = entry.getKey();
            JsonNode sectionNode = entry.getValue();

            SectionDefinition section = new SectionDefinition();
            section.name = sectionName;
            section.required = sectionNode.path("required").asBoolean(false);

            // Parse properties
            JsonNode propertiesNode = sectionNode.path("properties");
            if (propertiesNode.isObject()) {
                Iterator<Map.Entry<String, JsonNode>> propFields = propertiesNode.fields();
                while (propFields.hasNext()) {
                    Map.Entry<String, JsonNode> propEntry = propFields.next();
                    String propName = propEntry.getKey();
                    JsonNode propNode = propEntry.getValue();

                    SectionDefinition.PropertyDefinition prop = new SectionDefinition.PropertyDefinition();
                    prop.name = propName;
                    prop.required = propNode.path("required").asBoolean(false);
                    prop.type = propNode.path("type").asText(null);
                    prop.pattern = propNode.path("pattern").asText(null);

                    section.properties.put(propName, prop);
                }
            }

            sections.put(sectionName, section);
        }
    }

    private void parseValidationRules() {
        JsonNode rulesNode = schemaRoot.path("validation_rules");
        if (rulesNode.isMissingNode()) return;

        Iterator<Map.Entry<String, JsonNode>> fields = rulesNode.fields();
        while (fields.hasNext()) {
            Map.Entry<String, JsonNode> entry = fields.next();
            String ruleName = entry.getKey();
            JsonNode ruleNode = entry.getValue();

            String description = ruleNode.path("description").asText("");
            String severityStr = ruleNode.path("severity").asText("error");
            ValidationRule.Severity severity = "warning".equalsIgnoreCase(severityStr) ?
                    ValidationRule.Severity.WARNING : ValidationRule.Severity.ERROR;
            String pattern = ruleNode.path("pattern").asText(null);
            String check = ruleNode.path("check").asText(null);

            ValidationRule rule = new ValidationRule(ruleName, description, severity, pattern, check);
            validationRules.put(ruleName, rule);
        }
    }

    private void parseNodeTypes() {
        JsonNode typesNode = schemaRoot.path("node_types");
        if (typesNode.isMissingNode()) return;

        Iterator<Map.Entry<String, JsonNode>> fields = typesNode.fields();
        while (fields.hasNext()) {
            Map.Entry<String, JsonNode> entry = fields.next();
            String typeName = entry.getKey();
            JsonNode typeNode = entry.getValue();

            NodeTypeDefinition nodeType = new NodeTypeDefinition();
            nodeType.name = typeName;
            nodeType.description = typeNode.path("description").asText("");

            // Parse required parameters
            JsonNode requiredNode = typeNode.path("required_params");
            if (requiredNode.isArray()) {
                for (JsonNode param : requiredNode) {
                    nodeType.requiredParams.add(param.asText());
                }
            }

            // Parse optional parameters
            JsonNode optionalNode = typeNode.path("optional_params");
            if (optionalNode.isArray()) {
                for (JsonNode param : optionalNode) {
                    nodeType.optionalParams.add(param.asText());
                }
            }

            // Parse downstream node parameters
            JsonNode dsnodeNode = typeNode.path("dsnode_params");
            if (dsnodeNode.isArray()) {
                for (JsonNode param : dsnodeNode) {
                    nodeType.dsnodeParams.add(param.asText());
                }
            }

            // Parse groups of mutually exclusive parameters
            JsonNode exclusiveNode = typeNode.path("exclusive_params");
            if (exclusiveNode.isArray()) {
                for (JsonNode group : exclusiveNode) {
                    List<String> params = new ArrayList<>();
                    for (JsonNode param : group) {
                        params.add(param.asText());
                    }
                    nodeType.exclusiveParams.add(params);
                }
            }

            // Parse parameters overridden by a boolean parameter
            JsonNode overriddenNode = typeNode.path("overridden_params");
            if (overriddenNode.isArray()) {
                for (JsonNode entryNode : overriddenNode) {
                    List<String> params = new ArrayList<>();
                    for (JsonNode param : entryNode.path("params")) {
                        params.add(param.asText());
                    }
                    nodeType.overriddenParams.add(new NodeTypeDefinition.OverriddenParams(
                            entryNode.path("when_true").asText(), params));
                }
            }

            // Parse parameters that need one of a set of others
            JsonNode requiresNode = typeNode.path("requires_one_of");
            if (requiresNode.isArray()) {
                for (JsonNode entryNode : requiresNode) {
                    List<String> oneOf = new ArrayList<>();
                    for (JsonNode param : entryNode.path("one_of")) {
                        oneOf.add(param.asText());
                    }
                    nodeType.requiresOneOf.add(new NodeTypeDefinition.RequiresOneOf(
                            entryNode.path("param").asText(), oneOf));
                }
            }

            // Parse allowed outputs
            JsonNode allowedOutputsNode = typeNode.path("allowed_outputs");
            if (allowedOutputsNode.isArray()) {
                for (JsonNode output : allowedOutputsNode) {
                    nodeType.allowedOutputs.add(output.asText());
                }
            }

            // Parse parameter definitions
            JsonNode parametersNode = typeNode.path("parameters");
            if (parametersNode.isObject()) {
                Iterator<Map.Entry<String, JsonNode>> paramFields = parametersNode.fields();
                while (paramFields.hasNext()) {
                    Map.Entry<String, JsonNode> paramEntry = paramFields.next();
                    String paramName = paramEntry.getKey();
                    JsonNode paramNode = paramEntry.getValue();

                    ParameterDefinition paramDef = new ParameterDefinition();
                    paramDef.name = paramName;
                    paramDef.type = paramNode.path("type").asText("");
                    paramDef.description = paramNode.path("description").asText("");

                    // Parse count for number_sequence type
                    if (paramNode.has("count")) {
                        paramDef.count = paramNode.path("count").asInt();
                    }

                    // Parse min/max for numeric types
                    if (paramNode.has("min")) {
                        paramDef.min = paramNode.path("min").asDouble();
                    }
                    if (paramNode.has("max")) {
                        paramDef.max = paramNode.path("max").asDouble();
                    }

                    paramDef.notNan = paramNode.path("not_nan").asBoolean(false);
                    paramDef.finite = paramNode.path("finite").asBoolean(false);

                    // Parse pattern for custom validation, compiled once here rather
                    // than per property per lint pass
                    if (paramNode.has("pattern")) {
                        paramDef.pattern = paramNode.path("pattern").asText();
                        try {
                            paramDef.compiledPattern = Pattern.compile(paramDef.pattern);
                        } catch (java.util.regex.PatternSyntaxException e) {
                            logger.warn("Invalid regex pattern in schema for parameter {}: {}", paramName, paramDef.pattern);
                        }
                    }

                    paramDef.list = paramNode.path("list").asBoolean(false);

                    nodeType.parameterDefinitions.put(paramName, paramDef);
                }
            }

            nodeType.sealAllowedParams();
            nodeTypes.put(typeName, nodeType);
        }
    }

    private void parseDataTypes() {
        JsonNode typesNode = schemaRoot.path("data_types");
        if (typesNode.isMissingNode()) return;

        Iterator<Map.Entry<String, JsonNode>> fields = typesNode.fields();
        while (fields.hasNext()) {
            Map.Entry<String, JsonNode> entry = fields.next();
            String typeName = entry.getKey();
            JsonNode typeNode = entry.getValue();

            DataType dataType = new DataType();
            dataType.name = typeName;
            dataType.pattern = typeNode.path("pattern").asText(null);
            dataType.parse = typeNode.path("parse").asText(null);

            if (dataType.pattern != null) {
                try {
                    dataType.compiledPattern = Pattern.compile(dataType.pattern);
                } catch (Exception e) {
                    logger.warn("Invalid regex pattern for data type {}: {}", typeName, dataType.pattern);
                }
            }

            dataTypes.put(typeName, dataType);
        }
    }

    // Getters (unmodifiable views; see field comment)
    public String getVersion() { return version; }
    public Map<String, ValidationRule> getValidationRules() { return validationRulesView; }
    public Map<String, NodeTypeDefinition> getNodeTypes() { return nodeTypesView; }
    public Map<String, DataType> getDataTypes() { return dataTypesView; }
    public Map<String, SectionDefinition> getSections() { return sectionsView; }

    public ValidationRule getValidationRule(String name) { return validationRules.get(name); }
    /** The node type a {@code type} value names, in any case, as the engine reads it. */
    public NodeTypeDefinition getNodeType(String name) {
        return name == null ? null : nodeTypes.get(IniSyntax.fold(name.trim()));
    }
    public DataType getDataType(String name) { return dataTypes.get(name); }
    public SectionDefinition getSection(String name) { return sections.get(name); }

    /**
     * Get the default schema JSON content as a string.
     * This is useful for exporting the default schema to a file.
     */
    public static String getDefaultSchemaContent() throws Exception {
        try (InputStream stream = LinterSchema.class.getResourceAsStream(DEFAULT_SCHEMA_RESOURCE)) {
            if (stream == null) {
                throw new RuntimeException("Schema resource not found: " + DEFAULT_SCHEMA_RESOURCE);
            }
            return new String(stream.readAllBytes());
        }
    }

}