package com.kalix.ide.editor.autocomplete;

import com.kalix.ide.editor.EditorPosition;
import com.kalix.ide.language.ExpressionLanguage;
import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.schema.NodeTypeDefinition;
import com.kalix.ide.linter.schema.ParameterDefinition;
import com.kalix.ide.linter.schema.SectionDefinition;
import com.kalix.ide.utils.EngineNames;
import com.kalix.ide.utils.Name;
import org.fife.ui.autocomplete.BasicCompletion;
import org.fife.ui.autocomplete.Completion;
import org.fife.ui.autocomplete.DefaultCompletionProvider;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import javax.swing.text.BadLocationException;
import javax.swing.text.JTextComponent;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Supplier;

/**
 * Context-aware completion provider for Kalix INI model files.
 * Dynamically rebuilds completions on each invocation based on cursor context,
 * providing section headers, property names, node references, and output recorders.
 */
public class KalixCompletionProvider extends DefaultCompletionProvider {

    private static final Logger logger = LoggerFactory.getLogger(KalixCompletionProvider.class);

    private final LinterSchema schema;
    private final Supplier<INIModelParser.ParsedModel> modelSupplier;
    private final InputDataRegistry inputDataRegistry;
    private final InputFileScanner inputFileScanner;

    // The model-independent value completions — builtin functions, sim.*
    // variables and number words — built once. Per ADR-0004, this
    // avoids the library re-sorting the whole list after each per-request add:
    // a single addCompletions(List) sorts once.
    private final List<Completion> staticValueCompletions;

    private CompletionContext currentContext;

    // Anchor offset for value contexts: computed by scanning left from the caret
    // for contiguous word characters (alphanumeric, '.', '_'). Recomputed on each
    // invocation so it stays correct across multiple completion sessions.
    private int valueAnchorOffset = -1;

    enum ContextType {
        LINE_START,
        INPUT_FILE_DEFINITIONS,
        OUTPUT_RECORDERS,
        DOWNSTREAM_REFERENCE,
        GENERAL_VALUE,
        UNKNOWN
    }

    static class CompletionContext {
        ContextType type = ContextType.UNKNOWN;
        String sectionName;
        String nodeType;
        String propertyKey;
    }

    public KalixCompletionProvider(LinterSchema schema,
                                   Supplier<INIModelParser.ParsedModel> modelSupplier,
                                   InputDataRegistry inputDataRegistry,
                                   InputFileScanner inputFileScanner) {
        this.schema = schema;
        this.modelSupplier = modelSupplier;
        this.inputDataRegistry = inputDataRegistry;
        this.inputFileScanner = inputFileScanner;
        this.staticValueCompletions = buildStaticValueCompletions();
    }

    /**
     * Build the model-independent value completions once: the builtin functions
     * (name plus '(' so the call is ready for its arguments), the sim.*
     * variables, and nan and inf, all derived from {@link ExpressionLanguage}.
     */
    private List<Completion> buildStaticValueCompletions() {
        List<Completion> list = new ArrayList<>();
        for (ExpressionLanguage.Builtin fn : ExpressionLanguage.BUILTINS) {
            String text = fn.completionText();
            list.add(new BasicCompletion(this, fn.name() + "(", text, "<html><b>" + text + "</b></html>"));
        }
        for (ExpressionLanguage.SimVariable simVar : ExpressionLanguage.SIM_VARIABLES) {
            list.add(new BasicCompletion(this, simVar.name(), simVar.description(),
                    "<html><b>" + simVar.description() + "</b></html>"));
        }
        for (ExpressionLanguage.NumberWord word : ExpressionLanguage.NUMBER_WORDS) {
            list.add(new BasicCompletion(this, word.name(), word.description(),
                    "<html><b>" + word.description() + "</b></html>"));
        }
        return list;
    }

    @Override
    public List<Completion> getCompletions(JTextComponent tc) {
        clear();

        currentContext = detectContext(tc);

        // Manage the value anchor for value contexts.
        // Always recompute by scanning left for word characters so the anchor
        // stays correct across multiple completion sessions on the same line.
        boolean isValueContext = currentContext.type == ContextType.DOWNSTREAM_REFERENCE
                || currentContext.type == ContextType.GENERAL_VALUE;
        if (isValueContext) {
            valueAnchorOffset = computeWordStartOffset(tc, tc.getCaretPosition());
        } else {
            valueAnchorOffset = -1;
        }

        switch (currentContext.type) {
            case LINE_START:
                addSectionHeaderCompletions();
                if (currentContext.sectionName != null) {
                    addPropertyCompletions(currentContext.sectionName, currentContext.nodeType);
                }
                break;

            case INPUT_FILE_DEFINITIONS:
                addInputFileCompletions();
                break;

            case OUTPUT_RECORDERS:
                addOutputRecorderCompletions();
                break;

            case DOWNSTREAM_REFERENCE:
                addDownstreamNodeCompletions();
                break;

            case GENERAL_VALUE:
                addGeneralValueCompletions();
                break;

            default:
                break;
        }

        // Use substring matching instead of the library's prefix-only binary search.
        // This allows typing "Hinz" to match "node.0034_Hinze_Dam.volume".
        String enteredText = getAlreadyEnteredText(tc);
        List<Completion> results;

        if (enteredText == null || enteredText.isEmpty()) {
            results = new ArrayList<>(completions);
        } else {
            String filterLower = enteredText.toLowerCase();
            results = new ArrayList<>();
            for (Completion c : completions) {
                if (c.getReplacementText().toLowerCase().contains(filterLower)) {
                    results.add(c);
                }
            }
        }

        // Return a placeholder when no matches so the popup stays open.
        // The user can backspace to see real completions reappear.
        if (results.isEmpty() && currentContext.type != ContextType.UNKNOWN) {
            List<Completion> placeholder = new ArrayList<>();
            BasicCompletion noMatch = new BasicCompletion(this,
                    enteredText != null ? enteredText : "", "No matches");
            placeholder.add(noMatch);
            return placeholder;
        }

        return results;
    }

    @Override
    public String getAlreadyEnteredText(JTextComponent tc) {
        if (currentContext == null) {
            return super.getAlreadyEnteredText(tc);
        }

        try {
            int caretPos = tc.getCaretPosition();
            String textUpToCaret = tc.getText(0, caretPos);
            int lineStart = textUpToCaret.lastIndexOf('\n') + 1;
            String lineBeforeCursor = textUpToCaret.substring(lineStart);

            switch (currentContext.type) {
                case LINE_START:
                    return lineBeforeCursor.stripLeading();

                case INPUT_FILE_DEFINITIONS:
                case OUTPUT_RECORDERS:
                    return lineBeforeCursor.stripLeading();

                case DOWNSTREAM_REFERENCE:
                case GENERAL_VALUE:
                    if (valueAnchorOffset >= 0 && caretPos >= valueAnchorOffset) {
                        return tc.getText(valueAnchorOffset, caretPos - valueAnchorOffset);
                    }
                    return "";

                default:
                    return super.getAlreadyEnteredText(tc);
            }
        } catch (BadLocationException e) {
            return super.getAlreadyEnteredText(tc);
        }
    }

    @Override
    protected boolean isValidChar(char ch) {
        return super.isValidChar(ch) || ch == '[' || ch == ']' || ch == '.' || ch == '=' || ch == '/';
    }

    /**
     * Scans left from the given offset to find the start of a contiguous word
     * (alphanumeric, '.', '_' characters). Returns the offset where the word starts.
     * If no word chars are found (e.g., cursor is after a space), returns caretPos itself.
     */
    private int computeWordStartOffset(JTextComponent tc, int caretPos) {
        try {
            String text = tc.getText(0, caretPos);
            int i = text.length() - 1;
            while (i >= 0) {
                char ch = text.charAt(i);
                if (Character.isLetterOrDigit(ch) || ch == '.' || ch == '_') {
                    i--;
                } else {
                    break;
                }
            }
            return i + 1;
        } catch (BadLocationException e) {
            return caretPos;
        }
    }

    // --- Context detection ---

    private CompletionContext detectContext(JTextComponent tc) {
        CompletionContext ctx = new CompletionContext();
        try {
            int caretPos = tc.getCaretPosition();
            String fullText = tc.getText(0, tc.getDocument().getLength());
            EditorPosition position = EditorPosition.analyze(fullText, caretPos, modelSupplier.get());

            ctx.sectionName = position.getSectionName();
            ctx.nodeType = position.getNodeType();

            if (!position.isInValuePosition()) {
                // Outside a value: pick the per-section bare-line context, or
                // fall through to property-name / section-header completions.
                if ("data".equals(ctx.sectionName)) {
                    ctx.type = ContextType.INPUT_FILE_DEFINITIONS;
                } else if ("outputs".equals(ctx.sectionName)) {
                    ctx.type = ContextType.OUTPUT_RECORDERS;
                } else {
                    ctx.type = ContextType.LINE_START;
                }
                return ctx;
            }

            // Inside a value (including continuation lines of multi-line values):
            // pick downstream-reference completions when the property is one of
            // this node type's dsnode params, otherwise general value completions.
            ctx.propertyKey = position.getPropertyKey();
            if (ctx.nodeType != null && ctx.propertyKey != null) {
                NodeTypeDefinition nodeDef = schema.getNodeType(ctx.nodeType);
                if (nodeDef != null && nodeDef.dsnodeParams.contains(ctx.propertyKey)) {
                    ctx.type = ContextType.DOWNSTREAM_REFERENCE;
                    return ctx;
                }
            }
            ctx.type = ContextType.GENERAL_VALUE;

        } catch (Exception e) {
            logger.warn("Error detecting completion context", e);
            ctx.type = ContextType.UNKNOWN;
        }
        return ctx;
    }

    // --- Completion builders ---

    private void addSectionHeaderCompletions() {
        // Standard sections from schema
        for (Map.Entry<String, SectionDefinition> entry : schema.getSections().entrySet()) {
            String sectionName = entry.getKey();
            SectionDefinition sectionDef = entry.getValue();
            String headerText = "[" + sectionName + "]";

            BasicCompletion completion = new BasicCompletion(this, headerText + "\n",
                    null, formatSectionDescription(sectionName, sectionDef));
            addCompletion(completion);
        }

        // Node section prefix
        BasicCompletion nodeCompletion = new BasicCompletion(this, "[node.",
                null,
                "<html><b>[node.&lt;type&gt;.&lt;name&gt;]</b><br><br>"
                        + "Define a new model node.<br>"
                        + "Format: <code>[node.name]</code><br>"
                        + "Then add <code>type = &lt;node_type&gt;</code> on the next line.</html>");
        addCompletion(nodeCompletion);

        // Table section prefix
        BasicCompletion tableCompletion = new BasicCompletion(this, "[table.",
                null,
                "<html><b>[table.&lt;name&gt;]</b><br><br>"
                        + "Define a named lookup table, callable from expressions as "
                        + "<code>table.name(x)</code>.<br>"
                        + "Add <code>values = </code> rows of x, y breakpoints (1D), or "
                        + "<code>n_cols</code> and a keyed grid (2D).</html>");
        addCompletion(tableCompletion);

        // Function section
        BasicCompletion fnCompletion = new BasicCompletion(this, "[fn]\n",
                null,
                "<html><b>[fn]</b><br><br>"
                        + "Define reusable functions, called from expressions as "
                        + "<code>fn.name(args)</code>.<br>"
                        + "Each key is a signature: <code>name(a, b) = a + b</code>.</html>");
        addCompletion(fnCompletion);

        // Variable block prefix
        BasicCompletion varCompletion = new BasicCompletion(this, "[var.",
                null,
                "<html><b>[var.&lt;block&gt;]</b><br><br>"
                        + "Define published, scheduled calculations. Each key is a series, "
                        + "referable as <code>var.block.key</code> and recordable in "
                        + "<code>[outputs]</code>.</html>");
        addCompletion(varCompletion);
    }

    private void addPropertyCompletions(String sectionName, String nodeType) {
        if (sectionName.startsWith("node.") && nodeType != null) {
            NodeTypeDefinition nodeDef = schema.getNodeType(nodeType);
            if (nodeDef == null) {
                return;
            }

            for (String param : nodeDef.requiredParams) {
                if ("type".equals(param)) {
                    continue; // type is already set
                }
                addPropertyCompletion(param, nodeDef, "required");
            }
            for (String param : nodeDef.optionalParams) {
                addPropertyCompletion(param, nodeDef, "optional");
            }
            for (String param : nodeDef.dsnodeParams) {
                addPropertyCompletion(param, nodeDef, "downstream link");
            }
        } else if (sectionName.startsWith("table.")) {
            addCompletion(new BasicCompletion(this, "values = ",
                    null,
                    "<html><b>values</b> <i>(required)</i><br><br>"
                            + "The table values as comma-separated rows.<br>"
                            + "1D: rows of <code>x, y</code> breakpoints.<br>"
                            + "2D: a corner marker + column keys, then rows of "
                            + "<code>row_key, values...</code></html>"));
            addCompletion(new BasicCompletion(this, "n_cols = ",
                    null,
                    "<html><b>n_cols</b> <i>(optional)</i><br><br>"
                            + "Grid width, row-key column included.<br>"
                            + "Default 2 (a 1D table); greater than 2 declares a 2D table.</html>"));
            addCompletion(new BasicCompletion(this, "bilinear = true",
                    null,
                    "<html><b>bilinear</b> <i>(optional)</i><br><br>"
                            + "2D tables only. Interpolate between column keys as well as row keys,<br>"
                            + "clamped at the ends of both.<br>"
                            + "Default <code>false</code> (the column key must match exactly).</html>"));
        } else if ("kalix".equals(sectionName)) {
            SectionDefinition kalixSection = schema.getSection("kalix");
            if (kalixSection != null && kalixSection.properties != null) {
                for (SectionDefinition.PropertyDefinition prop : kalixSection.properties.values()) {
                    BasicCompletion completion = new BasicCompletion(this, prop.name + " = ",
                            null,
                            "<html><b>" + prop.name + "</b>"
                                    + (prop.type != null ? "<br>Type: <code>" + prop.type + "</code>" : "")
                                    + "</html>");
                    addCompletion(completion);
                }
            }
        }
        // inputs/outputs/constants sections don't have schema-defined properties
    }

    private void addPropertyCompletion(String paramName, NodeTypeDefinition nodeDef, String category) {
        ParameterDefinition paramDef = nodeDef.getParameterDefinition(paramName);
        String description = formatParameterDescription(paramName, paramDef, category);

        BasicCompletion completion = new BasicCompletion(this, paramName + " = ",
                null, description);
        addCompletion(completion);
    }

    private void addOutputRecorderCompletions() {
        INIModelParser.ParsedModel model = modelSupplier.get();
        if (model == null) {
            return;
        }

        for (INIModelParser.NodeSection node : model.getNodes().values()) {
            String nodeName = node.getNodeName().written();
            String nodeType = node.getNodeType();
            if (nodeType == null) {
                continue;
            }

            NodeTypeDefinition nodeDef = schema.getNodeType(nodeType);
            if (nodeDef == null) {
                continue;
            }

            for (String recorder : nodeDef.allowedOutputs) {
                String completionText = "node." + nodeName + "." + recorder;
                BasicCompletion completion = new BasicCompletion(this, completionText,
                        null,
                        formatRecorderDescription(nodeName, nodeType, recorder));
                addCompletion(completion);
            }
        }

        // var.<block>.<key> series are recordable in [outputs] too.
        addVarSeriesCompletions(model);
    }

    private void addInputFileCompletions() {
        if (inputFileScanner == null) {
            return;
        }
        // Cached listing with a coalesced background rescan — the recursive
        // directory walk no longer runs on the EDT per popup.
        for (String relativePath : inputFileScanner.getRelativePathsAndRefresh()) {
            String fileName = relativePath.substring(relativePath.lastIndexOf('/') + 1);
            BasicCompletion completion = new BasicCompletion(this, relativePath,
                    null,
                    "<html><b>" + fileName + "</b>"
                            + "<br><br>Path: " + relativePath + "</html>");
            addCompletion(completion);
        }
    }

    private void addDownstreamNodeCompletions() {
        INIModelParser.ParsedModel model = modelSupplier.get();
        if (model == null) {
            return;
        }

        for (INIModelParser.NodeSection node : model.getNodes().values()) {
            String nodeName = node.getNodeName().written();
            String nodeType = node.getNodeType();

            BasicCompletion completion = new BasicCompletion(this, nodeName,
                    null,
                    "<html><b>" + nodeName + "</b>"
                            + (nodeType != null ? "<br>Type: " + nodeType : "")
                            + "</html>");
            addCompletion(completion);
        }
    }

    private void addGeneralValueCompletions() {
        // Builtin functions, sim.* variables and number words do not depend on the parsed
        // model, so they are offered first - they surface even when no model
        // has parsed yet (the model-dependent completions below need one). Built
        // once (see the constructor); addCompletions sorts the batch once.
        addCompletions(staticValueCompletions);

        INIModelParser.ParsedModel model = modelSupplier.get();
        if (model == null) {
            return;
        }

        // Offer all node.name.recorder combinations
        for (INIModelParser.NodeSection node : model.getNodes().values()) {
            String nodeName = node.getNodeName().written();
            String nodeType = node.getNodeType();
            if (nodeType == null) {
                continue;
            }

            NodeTypeDefinition nodeDef = schema.getNodeType(nodeType);
            if (nodeDef == null) {
                continue;
            }

            for (String recorder : nodeDef.allowedOutputs) {
                String completionText = "node." + nodeName + "." + recorder;
                BasicCompletion completion = new BasicCompletion(this, completionText,
                        null,
                        formatRecorderDescription(nodeName, nodeType, recorder));
                addCompletion(completion);
            }
        }

        // Data series references from [data] section
        addDataSeriesCompletions(model);

        // Lookup table calls from [table.*] sections
        addTableCompletions(model);

        // User-defined function calls from the [fn] section
        addFnCompletions(model);

        // var.<block>.<key> series from [var.*] blocks
        addVarSeriesCompletions(model);
    }

    private void addFnCompletions(INIModelParser.ParsedModel model) {
        INIModelParser.Section fnSection = model.getSections().get("fn");
        if (fnSection == null) {
            return;
        }
        for (INIModelParser.Property prop : fnSection.getAllProperties()) {
            // Offered as the definition spells it
            com.kalix.ide.linter.model.FnRegistry.Signature sig =
                    com.kalix.ide.linter.model.FnRegistry.parseSignature(prop.getKey().written());
            if (sig.error() != null) {
                continue; // malformed keys are reported by the linter
            }
            String signature = "fn." + sig.name() + "(" + String.join(", ", sig.params()) + ")";
            // Insert the name plus '(' so the call is ready for its arguments.
            BasicCompletion completion = new BasicCompletion(this, "fn." + sig.name() + "(",
                    null,
                    "<html><b>" + signature + "</b>"
                            + "<br><br>User-defined function from the [fn] section.</html>");
            addCompletion(completion);
        }
    }

    private void addVarSeriesCompletions(INIModelParser.ParsedModel model) {
        for (INIModelParser.Section section : model.getSections().values()) {
            Name sectionName = section.getName();
            if (!sectionName.is("var") && !sectionName.folded().startsWith("var.")) {
                continue;
            }
            // Offered as the definition spells it
            String writtenName = sectionName.written();
            String blockName = sectionName.is("var") ? "" : writtenName.substring("var.".length());
            for (INIModelParser.Property prop : section.getAllProperties()) {
                String key = prop.getKey().written();
                if (prop.getKey().is("phase")) {
                    continue; // 'phase' is configuration, not a series
                }
                String completionText = "var." + blockName + "." + key;
                BasicCompletion completion = new BasicCompletion(this, completionText,
                        null,
                        "<html><b>" + completionText + "</b>"
                                + "<br><br>Variable series from [" + writtenName + "].</html>");
                addCompletion(completion);
            }
        }
    }

    private void addTableCompletions(INIModelParser.ParsedModel model) {
        for (INIModelParser.Section section : model.getSections().values()) {
            Name sectionName = section.getName();
            if (!sectionName.folded().startsWith("table.")) {
                continue;
            }
            // Offered as the definition spells it
            String tableName = sectionName.written().substring("table.".length());
            String reference = "table." + tableName;
            boolean is2d = tableIs2d(section);
            String callSignature = is2d
                    ? reference + "(col_key, row_key)"
                    : reference + "(x)";

            BasicCompletion completion = new BasicCompletion(this, reference,
                    null,
                    "<html><b>" + callSignature + "</b>"
                            + "<br><br>Lookup table: " + tableName
                            + "<br>Shape: " + tableShape(is2d, section)
                            + "</html>");
            addCompletion(completion);
        }
    }

    private String tableShape(boolean is2d, INIModelParser.Section tableSection) {
        if (!is2d) {
            return "1D (interpolated, clamped at ends)";
        }
        INIModelParser.Property bilinear = tableSection.getProperties().get("bilinear");
        if (bilinear != null && "true".equalsIgnoreCase(bilinear.getValue().trim())) {
            return "2D (bilinear, clamped at ends)";
        }
        return "2D (exact-match column, interpolated row)";
    }

    private boolean tableIs2d(INIModelParser.Section tableSection) {
        INIModelParser.Property nCols = tableSection.getProperties().get("n_cols");
        if (nCols == null) {
            return false;
        }
        try {
            return Integer.parseInt(nCols.getValue().trim()) > 2;
        } catch (NumberFormatException e) {
            return false;
        }
    }

    private void addDataSeriesCompletions(INIModelParser.ParsedModel model) {
        List<String> inputFiles = model.getInputFiles();
        if (inputFiles == null) {
            return;
        }

        // Trigger a non-blocking refresh check on the registry
        if (inputDataRegistry != null) {
            inputDataRegistry.refresh(inputFiles);
        }

        Set<String> offered = new HashSet<>();
        for (String filePath : inputFiles) {
            addDataSourceCompletions(cleanseFileName(filePath), filePath, offered);
        }

        // The engine also registers each source under its sanitised alias.
        for (Map.Entry<String, String> alias : model.getInputFileAliases().entrySet()) {
            String filePath = alias.getValue();
            if (filePath.isEmpty()) {
                continue; // a bare declaration has no file behind it
            }
            addDataSourceCompletions(EngineNames.sanitize(alias.getKey()), filePath, offered);
        }
    }

    // Offers by_index and by_name references for one source name, once per name.
    private void addDataSourceCompletions(String sourceName, String filePath, Set<String> offered) {
        if (sourceName.isEmpty() || !offered.add(sourceName)) {
            return;
        }

        // by_index.1 completion (always available)
        String byIndexText = "data." + sourceName + ".by_index.1";
        BasicCompletion byIndexCompletion = new BasicCompletion(this, byIndexText,
                null,
                "<html><b>" + byIndexText + "</b>"
                        + "<br><br>Data source: " + sourceName
                        + "<br>File: " + filePath
                        + "<br><br>Change the index number to select"
                        + "<br>a different series from this file.</html>");
        addCompletion(byIndexCompletion);

        // by_name completions from cached file headers
        if (inputDataRegistry == null) {
            return;
        }
        InputDataRegistry.CachedDataSource cached = inputDataRegistry.getDataSources().get(filePath);
        if (cached == null) {
            return;
        }
        for (String seriesName : cached.getSeriesNames()) {
            String byNameText = "data." + sourceName + ".by_name." + seriesName;
            BasicCompletion byNameCompletion = new BasicCompletion(this, byNameText,
                    null,
                    "<html><b>" + byNameText + "</b>"
                            + "<br><br>Data source: " + sourceName
                            + "<br>File: " + filePath
                            + "<br>Series: " + seriesName + "</html>");
            addCompletion(byNameCompletion);
        }
    }

    /**
     * Extracts the filename from a path and cleanses it for use as a data reference.
     * All non-alphanumeric characters are replaced with underscores.
     * e.g., "./some/folder/GS_daily-flows(all flows).csv" → "GS_daily_flows_all_flows__csv"
     */
    static String cleanseFileName(String filePath) {
        // Extract filename from path
        String fileName = filePath;
        int lastSlash = Math.max(filePath.lastIndexOf('/'), filePath.lastIndexOf('\\'));
        if (lastSlash >= 0) {
            fileName = filePath.substring(lastSlash + 1);
        }
        return EngineNames.sanitize(fileName);
    }

    // --- Description formatting ---

    private String formatParameterDescription(String paramName, ParameterDefinition paramDef, String category) {
        StringBuilder html = new StringBuilder("<html><b>");
        html.append(paramName).append("</b> <i>(").append(category).append(")</i>");

        if (paramDef != null) {
            if (paramDef.description != null && !paramDef.description.isEmpty()) {
                html.append("<br><br>").append(paramDef.description);
            }
            if (paramDef.type != null && !paramDef.type.isEmpty()) {
                html.append("<br>Type: <code>").append(paramDef.type).append("</code>");
            }
            if (paramDef.min != null) {
                html.append("<br>Min: ").append(formatNumber(paramDef.min));
            }
            if (paramDef.max != null) {
                html.append("<br>Max: ").append(formatNumber(paramDef.max));
            }
            if (paramDef.count != null) {
                html.append("<br>Expected values: ").append(paramDef.count);
            }
        }

        html.append("</html>");
        return html.toString();
    }

    private String formatRecorderDescription(String nodeName, String nodeType, String recorder) {
        return "<html><b>node." + nodeName + "." + recorder + "</b>"
                + "<br><br>Node: " + nodeName
                + "<br>Type: " + nodeType
                + "<br>Recorder: " + recorder
                + "</html>";
    }

    private String formatSectionDescription(String sectionName, SectionDefinition sectionDef) {
        StringBuilder html = new StringBuilder("<html><b>[" + sectionName + "]</b>");
        if (sectionDef.required) {
            html.append(" <i>(required)</i>");
        }
        if (sectionDef.properties != null && !sectionDef.properties.isEmpty()) {
            html.append("<br><br>Properties:");
            for (String propName : sectionDef.properties.keySet()) {
                html.append("<br>&nbsp;&nbsp;").append(propName);
            }
        }
        html.append("</html>");
        return html.toString();
    }

    private String formatNumber(Double value) {
        if (value == Math.floor(value) && !Double.isInfinite(value)) {
            return String.valueOf(value.intValue());
        }
        return String.valueOf(value);
    }
}
