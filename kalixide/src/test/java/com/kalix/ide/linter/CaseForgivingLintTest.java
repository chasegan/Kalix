package com.kalix.ide.linter;

import com.kalix.ide.linter.model.ValidationIssue;
import com.kalix.ide.linter.model.ValidationRule;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.parsing.INIModelParser;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Locale;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Section headers, keys, prefixes and names match ignoring case in the linter, as
 * they do in the engine; the written spelling is kept for display.
 */
class CaseForgivingLintTest {

    private static final class EnabledSchemaManager extends SchemaManager {
        private final LinterSchema schema = LinterSchema.loadDefault();

        @Override
        public LinterSchema getCurrentSchema() {
            return schema;
        }

        @Override
        public boolean isLintingEnabled() {
            return true;
        }
    }

    private static final String MIXED_CASE_MODEL = """
        [Kalix]
        Version = 0.0.1

        [Var.V]
        Phase = flow
        X = 2

        [NODE.Src]
        LOC = 0, 0
        Type = Inflow
        Inflow = Var.v.x + This.DSFLOW[-1, 0] + Node.SINK.dsflow[-1, 0] + Sim.Month
        DS_1 = sink

        [node.Sink]
        loc = 0, 10
        type = blackhole

        [Outputs]
        Node.SRC.DSFLOW
        var.V.X
        """;

    private static List<ValidationIssue> lint(String ini) {
        return new ModelLinter(new EnabledSchemaManager()).validate(ini, null).getIssues();
    }

    @Test
    void mixedCaseModelLintsClean() {
        assertEquals(List.of(), lint(MIXED_CASE_MODEL));
    }

    /** Capital I in a builtin, a table name, a function name and a var. */
    private static final String CAPITAL_I_MODEL = """
        [kalix]
        start = 2020-01-01
        end = 2020-01-10

        [fn]
        TWICE(XI) = 2 * XI

        [table.RATING]
        values = 0, 0,
                 10, 5

        [var.LIMITS]
        HIGH = 3

        [node.src]
        loc = 0, 0
        type = inflow
        inflow = IF(MIN(1, 2) > 0, table.RATING(1), FN.TWICE(1)) + var.LIMITS.HIGH + SIM.MONTH
        ds_1 = sink

        [node.sink]
        loc = 0, 10
        type = blackhole

        [outputs]
        node.src.dsflow
        """;

    /**
     * Capital I where the linter reports something: a function that calls itself, a
     * local named for a builtin, and account and RAS fields.
     */
    private static final String CAPITAL_I_ISSUES_MODEL = """
        [kalix]
        start = 2020-01-01
        end = 2020-01-10

        [fn]
        SPIN(XI) = FN.SPIN(XI)
        SHADOW(XI) = { IF = XI; IF }

        [node.src]
        loc = 0, 0
        type = inflow
        inflow = acc.MINE.INITIAL + acc.MINE.BOGUS_I + ras.RESET_I.FIRED + ras.RESET_I.BOGUS_I
        ds_1 = sink

        [node.sink]
        loc = 0, 10
        type = blackhole

        [outputs]
        node.src.dsflow
        """;

    private static List<String> messages(String ini) {
        return lint(ini).stream().map(issue -> issue.getLineNumber() + ": " + issue.getMessage()).toList();
    }

    /**
     * Under a Turkish locale {@code String.toLowerCase()} turns {@code I} into a
     * dotless {@code \u0131}, so a name folded that way stops matching.
     */
    @Test
    void aModelLintsTheSameUnderATurkishDefaultLocale() {
        assertEquals(List.of(), lint(CAPITAL_I_MODEL));
        List<String> issues = messages(CAPITAL_I_ISSUES_MODEL);
        assertTrue(issues.stream().anyMatch(m -> m.contains("'if'")), issues.toString());
        Locale saved = Locale.getDefault();
        try {
            Locale.setDefault(Locale.forLanguageTag("tr-TR"));
            assertEquals(List.of(), lint(CAPITAL_I_MODEL));
            assertEquals(issues, messages(CAPITAL_I_ISSUES_MODEL));
        } finally {
            Locale.setDefault(saved);
        }
    }

    @Test
    void lookupsFindSectionsKeysAndNodesInAnyCaseAndKeepTheWrittenSpelling() {
        INIModelParser.ParsedModel model = INIModelParser.parse(MIXED_CASE_MODEL);

        INIModelParser.Section kalix = model.getSections().get("KALIX");
        assertNotNull(kalix);
        assertEquals("kalix", kalix.getName().folded());
        assertEquals("Kalix", kalix.getName().written());
        assertEquals("version", kalix.getProperties().get("VERSION").getKey().folded());
        assertEquals("Version", kalix.getProperties().get("version").getKey().written());

        INIModelParser.NodeSection src = model.getNodes().get("SRC");
        assertNotNull(src);
        assertEquals("Src", src.getNodeName().written());
        assertEquals("node.src", src.getName().folded());
        assertEquals("Inflow", src.getNodeType());
        assertTrue(model.getSections().contains("node.SINK"));
    }

    @Test
    void aliasesAreKeyedAsTheEngineNamesTheSourceAndMapToThePath() {
        INIModelParser.ParsedModel model = INIModelParser.parse("[data]\nMy-Rain = ./Rain.csv\n");
        assertEquals("./Rain.csv", model.getInputFileAliases().get("my_rain"));
        assertEquals(2, model.getInputFileAliasLineNumbers().get("my_rain"));
    }

    @Test
    void aRepeatedSectionInAnotherCaseIsADuplicateNamingBothSpellings() {
        List<ValidationIssue> issues = lint("[kalix]\nversion = 0.0.1\n[Kalix]\nstart = 2020-01-01\n").stream()
            .filter(i -> "duplicate_section".equals(i.getRuleName())).toList();
        assertEquals(1, issues.size());
        assertEquals(3, issues.get(0).getLineNumber());
        assertTrue(issues.get(0).getMessage().contains("also defined as [kalix] on line 1; section names are not case sensitive"),
            issues.get(0).getMessage());
    }

    @Test
    void aRepeatedKeyInAnotherCaseIsADuplicate() {
        List<ValidationIssue> issues = lint("[node.a]\ntype = gauge\nloc = 1, 2\nLOC = 3, 4\n").stream()
            .filter(i -> "duplicate_key".equals(i.getRuleName())).toList();
        assertEquals(1, issues.size());
        assertEquals(4, issues.get(0).getLineNumber());
    }

    @Test
    void anUnknownParameterIsNamedAsWritten() {
        List<ValidationIssue> issues = lint("[node.a]\ntype = gauge\nloc = 1, 2\nAreaa = 3\n").stream()
            .filter(i -> "unknown_parameter".equals(i.getRuleName())).toList();
        assertEquals(1, issues.size());
        assertTrue(issues.get(0).getMessage().contains("'Areaa'"), issues.get(0).getMessage());
        assertEquals(ValidationRule.Severity.ERROR, issues.get(0).getSeverity(), "the engine refuses it");
    }

    @Test
    void aLinkToANodeWrittenInAnotherCaseResolves() {
        String ini = "[node.Up]\ntype = gauge\nloc = 1, 2\nds_1 = DOWN\n\n[node.down]\ntype = blackhole\nloc = 1, 3\n";
        assertEquals(List.of(), lint(ini).stream()
            .filter(i -> i.getRuleName().contains("reference") || i.getRuleName().contains("ordering")).toList());
    }

    @Test
    void outputMessagesQuoteTheEntryAsWritten() {
        List<ValidationIssue> issues = lint("[node.Dam]\ntype = blackhole\nloc = 0, 0\n\n[outputs]\nNode.Dam.BOGUS\nNode.Weir.dsflow\nVar.Flows.X\n");
        List<String> messages = issues.stream().map(ValidationIssue::getMessage).toList();
        assertTrue(messages.contains("Output reference points to non-existent node: Weir"), messages.toString());
        assertTrue(messages.stream().anyMatch(m -> m.startsWith("Output property 'BOGUS' is not allowed")), messages.toString());
        assertTrue(messages.stream().anyMatch(m -> m.startsWith("Output reference points to unknown var block: Flows")),
            messages.toString());
    }

    @Test
    void signatureMessagesQuoteTheSignatureAsWritten() {
        List<String> messages = lint("[fn]\nMyFn(A, a) = A\nTwice(x) = x\nTWICE(y) = y\n").stream()
            .map(ValidationIssue::getMessage).toList();
        assertTrue(messages.contains("Duplicate parameter 'a' in signature 'MyFn(A, a)'"), messages.toString());
        assertTrue(messages.stream().anyMatch(m -> m.startsWith("Duplicate function 'TWICE'")), messages.toString());
    }

    @Test
    void anAnnotationWithNoEffectNamesTheHeaderAsWritten() {
        List<String> messages = lint("#@aka = Main\n[Kalix]\nversion = 0.0.1\n").stream()
            .map(ValidationIssue::getMessage).toList();
        assertTrue(messages.contains("'aka' has no effect on [Kalix]"), messages.toString());
    }
}
