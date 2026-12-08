package com.kalix.ide.linter.validators;

import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.model.ValidationRule;
import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.utils.ValidationUtils;

import java.io.File;

/**
 * Validates that downstream node references (ds_1, ds_2, etc.) point to nodes
 * that appear below the current node in the model file.
 *
 * This enforces proper flow ordering in the model definition.
 */
public class NodeOrderingValidator implements ValidationStrategy {

    @Override
    public void validate(INIModelParser.ParsedModel model, LinterSchema schema,
                         ValidationResult result, File baseDirectory) {
        ValidationRule rule = schema.getValidationRule("node_ordering");
        ValidationRule.Severity severity = (rule != null) ? rule.getSeverity() : ValidationRule.Severity.ERROR;


        // Check each node's downstream references. Uses the shared ds_N rule:
        // ds_1_outlet / ds_1_order values are not node names and must not be
        // ordering-checked (a startsWith("ds_") match here used to disagree
        // with ReferenceValidator's deliberate ^ds_\d+$).
        for (INIModelParser.NodeSection node : model.getNodes().values()) {
            for (INIModelParser.Property prop : node.getProperties().values()) {
                if (!ValidationUtils.isDsNodeParam(prop.getKey().folded())) {
                    continue;
                }

                INIModelParser.NodeSection referenced = model.getNodes().get(prop.getValue());

                // Skip if referenced node doesn't exist (ReferenceValidator handles that)
                if (referenced == null) {
                    continue;
                }

                // Check if referenced node appears BELOW current node
                if (referenced.getStartLine() <= node.getStartLine()) {
                    result.addIssue(prop.getLineNumber(),
                            "Can only link to nodes that appear below this node in the model file",
                            severity, "node_ordering");
                }
            }
        }
    }

    @Override
    public String getDescription() {
        return "Node ordering validation";
    }
}
