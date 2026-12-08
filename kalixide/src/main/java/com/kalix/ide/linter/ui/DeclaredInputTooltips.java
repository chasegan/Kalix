package com.kalix.ide.linter.ui;

import com.kalix.ide.linter.parsing.DeclaredInputs;
import com.kalix.ide.linter.parsing.INIModelParser;

import java.util.Map;
import java.util.function.Supplier;

/**
 * The hover tip for a {@code [data]} line that declares an input: it says that the
 * line reads no file, and how to read a file of that name. A declaration is not an
 * issue, so it has no highlight; the tip is there for a modeller who wonders why a
 * name is not being read as a file.
 *
 * <p>The declared lines are worked out once per parsed model and kept while the
 * model is the same object, because the tooltip manager asks on every mouse move.</p>
 */
public final class DeclaredInputTooltips implements HoverTipSupplier.Source {

    private final Supplier<INIModelParser.ParsedModel> modelSupplier;

    private INIModelParser.ParsedModel memoModel;
    private Map<Integer, String> memoDeclared = Map.of();

    public DeclaredInputTooltips(Supplier<INIModelParser.ParsedModel> modelSupplier) {
        this.modelSupplier = modelSupplier;
    }

    @Override
    public String tipAt(int line, int offset) {
        INIModelParser.ParsedModel model = modelSupplier.get();
        if (model == null) {
            return null;
        }
        if (model != memoModel) {
            memoModel = model;
            memoDeclared = DeclaredInputs.byLine(model);
        }
        String name = memoDeclared.get(line);
        return name == null ? null : html(name);
    }

    /** The tip HTML. Package-private for tests. */
    static String html(String name) {
        String escaped = HoverTipSupplier.escapeHtml(name);
        return "<html><font color='" + PropertyTooltips.HELP_COLOUR + "'><b>&#x24D8;</b></font>&nbsp; "
            + "<b>" + escaped + "</b> <i>(declared input)</i>"
            + "<br><br>Declares an input and reads no file. Its data is supplied before the run."
            + "<br>To read a file of this name, write <code>./" + escaped + "</code>"
            + "</html>";
    }
}
