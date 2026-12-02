package com.kalix.ide.editor.commands;

import com.kalix.ide.editor.EnhancedTextEditor;
import com.kalix.ide.linter.parsing.INIModelParser;
import org.junit.jupiter.api.Test;

import java.util.Comparator;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Names match ignoring case in the editing commands: a rename conforms every spelling
 * of the name and keeps the text around it as written, and the link surgery finds keys
 * and targets in any case.
 */
class CommandExecutorCaseTest {

    private static CommandExecutor detector() {
        return new CommandExecutor(null, null, null);
    }

    private static String apply(String text, List<CommandExecutor.TextReplacement> replacements) {
        String[] lines = text.split("\n", -1);
        replacements.stream()
            .sorted(Comparator.comparingInt(CommandExecutor.TextReplacement::getLineNumber)
                .thenComparingInt(CommandExecutor.TextReplacement::getStartColumn)
                .reversed())
            .forEach(r -> {
                String line = lines[r.getLineNumber() - 1];
                int start = r.getStartColumn();
                assertTrue(line.regionMatches(start, r.getOldText(), 0, r.getOldText().length()),
                    "replacement must address its text: " + r.getOldText() + " @ " + start + " in '" + line + "'");
                lines[r.getLineNumber() - 1] =
                    line.substring(0, start) + r.getNewText() + line.substring(start + r.getOldText().length());
            });
        return String.join("\n", lines);
    }

    @Test
    void renamingANodeConformsEverySpellingAndKeepsPrefixesAsWritten() {
        String model = """
            [Var.V]
            x = Node.DAM.dsflow[-1, 0]

            [ NODE.Dam ]
            type = storage

            [node.weir]
            type = regulated_user
            DS_1 = dam
            regulated = up, DAM
            demand = node.dam.dsflow + data.rain.by_index.0

            [fn]
            f(a) = a + NODE.Dam.volume

            [outputs]
            Node.dam.dsflow
            """;
        INIModelParser.ParsedModel parsed = INIModelParser.parse(model);
        String result = apply(model, detector().findNodeReferences(model, "Dam", "Lake", parsed));

        String expected = """
            [Var.V]
            x = Node.Lake.dsflow[-1, 0]

            [ NODE.Lake ]
            type = storage

            [node.weir]
            type = regulated_user
            DS_1 = Lake
            regulated = up, Lake
            demand = node.Lake.dsflow + data.rain.by_index.0

            [fn]
            f(a) = a + NODE.Lake.volume

            [outputs]
            Node.Lake.dsflow
            """;
        assertEquals(expected, result);
    }

    @Test
    void renamingAnAliasFindsItInAnyCaseAndWritesItAsTheEngineNamesIt() {
        String model = """
            [data]
            My-Rain = ./rain.csv

            [node.a]
            rain = DATA.my_rain.by_index.0 + data.MY_RAIN.by_index.1

            [var.v]
            x = data.my_rain.by_name.flow

            [outputs]
            data.My_Rain.by_index.0
            """;
        INIModelParser.ParsedModel parsed = INIModelParser.parse(model);
        String result = apply(model, detector().findInputFileAliasReferences(model, "My-Rain", "wet", parsed));

        String expected = """
            [data]
            wet = ./rain.csv

            [node.a]
            rain = DATA.wet.by_index.0 + data.wet.by_index.1

            [var.v]
            x = data.wet.by_name.flow

            [outputs]
            data.wet.by_index.0
            """;
        assertEquals(expected, result);
    }

    @Test
    void aLinkIsRepointedWhateverTheCaseOfItsKeyAndNames() {
        String text = "[Node.Up]\nDS_1 = DOWN\n\n[node.down]\nloc = 0, 0\n";
        CommandExecutor.TextEdit edit = CommandExecutor.dsValueReassignment(text, "up", "Down", "mid");
        assertNotNull(edit);
        String result = text.substring(0, edit.start()) + edit.replacement() + text.substring(edit.end());
        assertEquals("[Node.Up]\nDS_1 = mid\n\n[node.down]\nloc = 0, 0\n", result);
    }

    @Test
    void theFirstFreeOutletCountsKeysInAnyCase() {
        assertEquals(2, CommandExecutor.firstFreeDsIndex("[node.a]\nDS_1 = b\n"));
    }

    private static final String ALIASED = "[data]\nRain = ./rain.csv\nflows.csv\nother = ./other.csv\n\n"
        + "[node.a]\ntype = inflow\ninflow = data.RAIN.by_index.0 + DATA.rain.by_index.1\n";

    /** Renames the alias {@code Rain} through the executor; returns the text, or null if refused. */
    private static String renameRain(String newAlias, String[] written) {
        EnhancedTextEditor editor = new EnhancedTextEditor();
        editor.setText(ALIASED);
        CommandExecutor executor =
            new CommandExecutor(editor.getTextArea(), null, editor::applyAtomicReplacements);
        written[0] = executor.renameInputFileAlias("Rain", newAlias, INIModelParser.parse(ALIASED));
        String text = editor.getText();
        editor.dispose();
        return written[0] != null ? text : null;
    }

    @Test
    void aRenamedAliasIsWrittenAsTypedInTheDeclarationAndEveryReference() {
        String[] written = new String[1];
        String result = renameRain(" WetSeason ", written);
        assertEquals("WetSeason", written[0], "the dialog reports what was written");
        assertEquals(ALIASED.replace("Rain = ", "WetSeason = ")
            .replace("data.RAIN.", "data.WetSeason.").replace("DATA.rain.", "DATA.WetSeason."), result);
    }

    @Test
    void aChangeOfCaseAloneConformsTheDeclarationAndReferences() {
        String[] written = new String[1];
        String result = renameRain("rain", written);
        assertEquals("rain", written[0]);
        assertEquals(ALIASED.replace("Rain = ", "rain = ").replace("data.RAIN.", "data.rain."), result);
    }

    @Test
    void anAliasThatBreaksTheNameRuleIsRefused() {
        assertNull(renameRain("Wet Season", new String[1]));
        assertNull(renameRain("wet-season", new String[1]));
    }

    @Test
    void anAliasMayStartWithADigitOrUnderscoreAsTheEngineReadsIt() {
        String[] written = new String[1];
        assertNotNull(renameRain("410001", written));
        assertEquals("410001", written[0]);
        assertNotNull(renameRain("_tmp", new String[1]));
    }

    @Test
    void anAliasThatClashesWithAnotherInputIgnoringCaseIsRefused() {
        assertNull(renameRain("OTHER", new String[1]), "another alias");
        assertNull(renameRain("Flows_CSV", new String[1]), "a file named after its file name");
        assertNotNull(renameRain("Rain_CSV", new String[1]), "the aliased file's own name is no clash");
    }

    private static final String UNALIASED = "[data]\nflows.csv\nRain = ./rain.csv\n\n"
        + "[node.a]\ntype = inflow\ninflow = data.flows_csv.by_index.1\n";

    /** Adds an alias to {@code flows.csv} through the executor; returns the text, or null if refused. */
    private static String aliasFlows(String newAlias) {
        EnhancedTextEditor editor = new EnhancedTextEditor();
        editor.setText(UNALIASED);
        CommandExecutor executor =
            new CommandExecutor(editor.getTextArea(), null, editor::applyAtomicReplacements);
        boolean added = executor.addInputFileAlias("flows.csv", newAlias, INIModelParser.parse(UNALIASED));
        String text = editor.getText();
        editor.dispose();
        return added ? text : null;
    }

    @Test
    void anAddedAliasIsWrittenAsTyped() {
        String result = aliasFlows(" Flows ");
        assertNotNull(result);
        assertTrue(result.contains("Flows = flows.csv"), result);
        assertTrue(result.contains("data.Flows.by_index.1"), result);
    }

    @Test
    void anAddedAliasThatBreaksTheNameRuleOrClashesIsRefused() {
        assertNull(aliasFlows("Wet Season"));
        assertNull(aliasFlows("RAIN"), "another alias, ignoring case");
        assertNotNull(aliasFlows("Flows_CSV"), "the file's own name is no clash");
    }

    @Test
    void theSuggestedAliasIsAccepted() {
        String suggestion = AddInputFileAliasCommand.suggestAlias("./data/410001.csv");
        assertEquals("410001", suggestion);
        assertNotNull(aliasFlows(suggestion));
    }

    @Test
    void renamingANodeLeavesLongerNamesCommentsAndDataPathsAlone() {
        String model = """
            [data]
            ./A/a.csv
            a = ./a/flows.csv

            [node.A]
            type = gauge

            [node.ab]
            type = gauge
            inflow = node.ab.dsflow + node.A.dsflow  # node.a.dsflow feeds this
            regulated = ab, a_b

            [outputs]
            node.AB.dsflow
            """;
        INIModelParser.ParsedModel parsed = INIModelParser.parse(model);
        String result = apply(model, detector().findNodeReferences(model, "a", "z", parsed));

        String expected = model.replace("[node.A]", "[node.z]").replace("+ node.A.dsflow", "+ node.z.dsflow");
        assertEquals(expected, result);
    }
}
