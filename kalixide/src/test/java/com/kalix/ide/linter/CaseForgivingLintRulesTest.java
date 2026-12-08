package com.kalix.ide.linter;

import com.kalix.ide.linter.model.ValidationIssue;
import com.kalix.ide.linter.model.ValidationRule;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Linter rules that follow the engine's reading of case and numbers: definition names
 * in upper case, unknown sections and [kalix] keys, ds_N numbering, [outputs] entries
 * repeated in another case, leading '+' on numbers, whole months, and input files whose
 * column names collide.
 */
class CaseForgivingLintRulesTest {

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

    private static List<ValidationIssue> lint(String ini, File baseDirectory) {
        return new ModelLinter(new EnabledSchemaManager()).validate(ini, baseDirectory).getIssues();
    }

    private static List<ValidationIssue> lint(String ini) {
        return lint(ini, null);
    }

    private static List<ValidationIssue> issues(String rule, List<ValidationIssue> all) {
        return all.stream().filter(i -> rule.equals(i.getRuleName())).toList();
    }

    @Test
    void definitionNamesMayBeWrittenInUpperCase() {
        String ini = """
            [kalix]
            version = 0.0.1

            [fn]
            Area(W, H) = W * H

            [Var.Flows]
            Total = fn.AREA(2, 3)

            [node.u]
            type = unregulated_user
            loc = 0, 0
            accounts = Pool_A, POOL_b
            demand = var.flows.TOTAL
            """;
        assertEquals(List.of(), lint(ini));
    }

    @Test
    void anInvalidDefinitionNameIsToldTheRule() {
        List<ValidationIssue> all = lint("[kalix]\nversion = 0.0.1\n\n[var.1v]\nx = 1\n");
        assertTrue(all.stream().anyMatch(i -> i.getMessage().contains("start with a letter; use letters, digits and underscores")),
            all.toString());
    }

    @Test
    void anUnknownSectionIsAnErrorAndKnownOnesMatchInAnyCase() {
        String ini = "[KALIX]\nversion = 0.0.1\n\n[Kalixx]\nx = 1\n\n[Inputs]\na.csv\n\n[CONST]\nk = 1\n\n[FN]\nf(x) = x\n";
        List<ValidationIssue> unknown = issues("unknown_section", lint(ini));
        assertEquals(2, unknown.size(), unknown.toString());
        assertEquals("Unknown section [Kalixx]", unknown.get(0).getMessage());
        assertEquals(4, unknown.get(0).getLineNumber());
        assertTrue(unknown.get(1).getMessage().contains("renamed to [data]"), unknown.get(1).getMessage());
        assertEquals(ValidationRule.Severity.ERROR, unknown.get(0).getSeverity());
    }

    @Test
    void kalixTakesOnlyStartEndAndVersionInAnyCase() {
        String ini = "[Kalix]\nVERSION = 0.0.1\nStart = 2020-01-01\nEND = 2020-12-31\nStop = 2021-01-01\n";
        List<ValidationIssue> unknown = issues("unknown_kalix_key", lint(ini));
        assertEquals(1, unknown.size(), unknown.toString());
        assertEquals(5, unknown.get(0).getLineNumber());
        assertTrue(unknown.get(0).getMessage().contains("'Stop'"), unknown.get(0).getMessage());
    }

    @Test
    void aDsNumberWithASignOrLeadingZerosIsAnError() {
        String ini = "[node.a]\ntype = gauge\nloc = 0, 0\nds_01 = b\nDS_+2 = b\nDS_1 = b\n\n[node.b]\ntype = blackhole\nloc = 0, 1\n";
        List<ValidationIssue> ds = issues("ds_index_format", lint(ini));
        assertEquals(2, ds.size(), ds.toString());
        assertTrue(ds.get(0).getMessage().contains("'ds_01' as 'ds_1'"), ds.get(0).getMessage());
        assertTrue(ds.get(1).getMessage().contains("'DS_+2' as 'ds_2'"), ds.get(1).getMessage());
    }

    @Test
    void anOutputRepeatedInAnotherCaseIsAWarningAndAnExactRepeatIsNot() {
        String ini = "[node.a]\ntype = blackhole\nloc = 0, 0\n\n[outputs]\nnode.a.dsflow\nnode.a.dsflow\nNode.A.DSFLOW\n";
        List<ValidationIssue> repeats = issues("output_case_duplicate", lint(ini));
        assertEquals(1, repeats.size(), repeats.toString());
        assertEquals(8, repeats.get(0).getLineNumber());
        assertEquals(ValidationRule.Severity.WARNING, repeats.get(0).getSeverity());
        assertTrue(repeats.get(0).getMessage().contains("recorded once, as 'node.a.dsflow'"), repeats.get(0).getMessage());
    }

    @Test
    void numbersMayCarryALeadingPlus() {
        String ini = "[node.a]\ntype = storage\nloc = +1, +2\ndimensions = 1\ninitial_volume = +5\n";
        List<ValidationIssue> all = lint(ini);
        assertEquals(List.of(), issues("invalid_number", all));
        assertEquals(List.of(), issues("coordinate_format", all));
    }

    @Test
    void anAnnualCapMonthMustBeAWholeMonth() {
        String base = "[node.u]\ntype = unregulated_user\nloc = 0, 0\nannual_cap = ";
        assertEquals(1, issues("invalid_string_format", lint(base + "100, 7.9\n")).size());
        assertEquals(1, issues("invalid_string_format", lint(base + "100, 13\n")).size());
        assertEquals(List.of(), issues("invalid_string_format", lint(base + "100, 07\n")));
        assertEquals(List.of(), issues("invalid_string_format", lint(base + "+100, +7\n")));
    }

    @Test
    void anInputFileWhoseColumnsCollideOnceSanitisedIsAWarning(@TempDir Path dir) throws IOException {
        Files.writeString(dir.resolve("flows.csv"), "Date,Flow,FLOW\n2020-01-01,1,2\n");
        Files.writeString(dir.resolve("clean.csv"), "Date,Flow A,Flow B\n2020-01-01,1,2\n");
        List<ValidationIssue> collisions = issues("column_name_collision",
            lint("[data]\nflows.csv\nclean.csv\n", dir.toFile()));
        assertEquals(1, collisions.size(), collisions.toString());
        assertEquals(2, collisions.get(0).getLineNumber());
        assertTrue(collisions.get(0).getMessage().contains("'flow'"), collisions.get(0).getMessage());
    }

    @Test
    void numbersTakeEveryShapeTheEnginesFloatParseTakes() {
        LinterSchema schema = LinterSchema.loadDefault();
        for (String n : List.of(".5", "1.", "+.5", "1e1", "1.e5", "-2.5E-3")) {
            assertTrue(schema.getDataType("number").matches(n), n);
        }
        assertTrue(schema.getDataType("coordinates").matches("1., .2"));
        assertTrue(schema.getDataType("number_sequence").matches(".5, 1., 1e1,"));
        assertTrue(!schema.getDataType("number").matches("."), "a dot alone is no number");
        assertTrue(!schema.getDataType("number").matches("1e"), "an exponent needs digits");

        String base = "[node.u]\ntype = unregulated_user\nloc = 0, 0\nannual_cap = ";
        assertEquals(List.of(), issues("invalid_string_format", lint(base + ".5, 7\n")));
        assertEquals(List.of(), issues("invalid_string_format", lint(base + "1e2, 7\n")), "the cap reads as a float");
        assertEquals(1, issues("invalid_string_format", lint(base + "100, 1e1\n")).size(), "the month stays whole");
    }

    @Test
    void aCropSeasonLengthMayCarryALeadingPlus() {
        String crop = "[crop.c]\nroot_depth = 1\nkcb = 0.5\nseason_len = ";
        assertEquals(List.of(), issues("invalid_crop_season_len", lint(crop + "+120\n")));
        assertEquals(1, issues("invalid_crop_season_len", lint(crop + "-120\n")).size());
        assertEquals(1, issues("invalid_crop_season_len", lint(crop + "99999999999\n")).size(), "past u32");
        assertEquals(List.of(), issues("invalid_crop_season_len", lint(crop + "00000000000120\n")), "leading zeros");
    }

    @Test
    void aSingleKcbWithATrailingCommaIsRefused() {
        List<ValidationIssue> kc = issues("invalid_crop_kc", lint("[crop.c]\nroot_depth = 1\nkcb = 0.5,\n"));
        assertEquals(1, kc.size(), kc.toString());
        assertEquals(List.of(), issues("invalid_crop_kc", lint("[crop.c]\nroot_depth = 1\nkcb = 0.5\n")));
    }

    @Test
    void aLineWithNoKeyOrValueInAKeyedSectionIsAnError() {
        String ini = "[kalix]\nversion = 0.0.1\n\n[node.a]\ntype = inflow\nloc = 0, 0\nfoo\n= 5\n\n"
            + "[const]\nconst.k = 1\nbar\n\n[data]\nrain\n\n[outputs]\nnode.a.dsflow\n";
        List<ValidationIssue> bare = issues("bare_line", lint(ini));
        assertEquals(List.of(7, 8, 12), bare.stream().map(ValidationIssue::getLineNumber).toList(), bare.toString());
        // The engine reads a bare key in a var block as an empty expression
        assertEquals(List.of(), issues("bare_line", lint("[kalix]\nversion = 0.0.1\n\n[var.v]\nfoo\n")));
    }

    @Test
    void aNodeAccountGroupOrRasHeaderNeedsAName() {
        List<ValidationIssue> empty = issues("empty_section_name",
            lint("[kalix]\nversion = 0.0.1\n\n[node.]\ntype = inflow\n\n[Acc.]\n\n[ras.]\n\n[node.a]\ntype = inflow\n"));
        assertEquals(List.of(4, 7, 9), empty.stream().map(ValidationIssue::getLineNumber).toList(), empty.toString());
    }

    @Test
    void aConstantNameStartsWithALetterAfterItsPrefix() {
        String ini = "[kalix]\nversion = 0.0.1\n\n[const]\nconst.Rate = 1\nk = 2\nconst.a.b = 3\n"
            + "const._a = 4\nconst.1a = 5\n_b = 6\nconst.c. = 7\n";
        List<ValidationIssue> bad = issues("invalid_constant_name", lint(ini));
        assertEquals(List.of(8, 9, 10, 11), bad.stream().map(ValidationIssue::getLineNumber).toList(), bad.toString());
    }

    @Test
    void aModelWithNoPropertiesStillGetsItsSectionAndKalixKeyErrors() {
        assertEquals(1, issues("unknown_section", lint("[kalix]\n[foo]\n")).size());
        assertEquals(1, issues("unknown_kalix_key", lint("[kalix]\nversion\n")).size());
        assertEquals(List.of(), lint("[kalix]\n"), "an otherwise empty model has nothing to report");
    }

    @Test
    void inputsWhoseNamesCollideOnceSanitisedAreAWarning(@TempDir Path dir) throws IOException {
        Files.createDirectories(dir.resolve("b"));
        for (String f : List.of("flow.csv", "b/Flow.CSV", "col.csv", "p.csv")) {
            Files.writeString(dir.resolve(f), "Date,Q\n2020-01-01,1\n");
        }
        List<ValidationIssue> files = issues("input_name_collision",
            lint("[data]\nflow.csv\nb/Flow.CSV\n", dir.toFile()));
        assertEquals(1, files.size(), files.toString());
        assertEquals(3, files.get(0).getLineNumber());
        assertTrue(files.get(0).getMessage().contains("'flow_csv'"), files.get(0).getMessage());

        assertEquals(1, issues("input_name_collision",
            lint("[data]\nflow.csv\nflow_csv = col.csv\n", dir.toFile())).size(), "an alias against a file name");
        assertEquals(1, issues("input_name_collision",
            lint("[data]\np-1 = col.csv\np_1 = p.csv\n", dir.toFile())).size(), "two aliases");
    }

    @Test
    void inputsOfOneFileOrAliasedFilesOfOneNameDoNotCollide(@TempDir Path dir) throws IOException {
        Files.createDirectories(dir.resolve("b"));
        Files.writeString(dir.resolve("flow.csv"), "Date,Q\n2020-01-01,1\n");
        Files.writeString(dir.resolve("b/flow.csv"), "Date,Q\n2020-01-01,1\n");
        assertEquals(List.of(), issues("input_name_collision",
            lint("[data]\nflow.csv\nup = ./flow.csv\nflow_csv = flow.csv\n", dir.toFile())));
        assertEquals(List.of(), issues("input_name_collision",
            lint("[data]\nup = flow.csv\ndown = b/flow.csv\n", dir.toFile())));
    }

    @Test
    void unknownSectionIsSilentOnAnOptimisationConfigAndOnSectionsOtherRulesOwn() {
        String config = "[optimisation]\nalgorithm = de\n\n[Term.A]\nsimulated = node.a.dsflow\n\n[parameters]\nnode.a.x = 1\n";
        assertEquals(List.of(), issues("unknown_section", lint(config)));
        String model = "[kalix]\nversion = 0.0.1\n\n[var]\nx = 1\n\n[fn.group]\nf(x) = x\n";
        assertEquals(List.of(), issues("unknown_section", lint(model)));
    }

    @Test
    void integersAndSequencesMayCarryALeadingPlus() {
        LinterSchema schema = LinterSchema.loadDefault();
        assertTrue(schema.getDataType("integer").matches("+3"));
        assertTrue(schema.getDataType("number_sequence").matches("+1, -2, +3.5,"));
        assertTrue(!schema.getDataType("integer").matches("++3"));
    }

    @Test
    void demandCarryoverTakesAMonthOnlyAfterTrueAndOneTrailingComma() {
        String base = "[node.u]\ntype = unregulated_user\nloc = 0, 0\ndemand_carryover = ";
        assertEquals(1, issues("invalid_string_format", lint(base + "false, 7\n")).size());
        assertEquals(List.of(), issues("invalid_string_format", lint(base + "true, 7\n")));
        assertEquals(List.of(), issues("invalid_string_format", lint(base + "true,\n")));
        assertEquals(1, issues("invalid_string_format", lint(base + "true,,\n")).size());
    }

    @Test
    void aListValueMayEndInOneCommaButHasNoEmptyPart() {
        String user = "[node.u]\ntype = unregulated_user\nloc = 0, 0,\naccounts = a, B,\n";
        List<ValidationIssue> all = lint(user);
        assertEquals(List.of(), issues("invalid_string_format", all));
        assertEquals(List.of(), issues("coordinate_format", all));
        assertEquals(1, issues("invalid_string_format", lint("[node.u]\ntype = unregulated_user\nloc = 0, 0\naccounts = a,, b\n")).size());

        String gr4j = "[node.g]\ntype = gr4j\nloc = 0, 0\narea = 1\nrain = 1\nevap = 1\nparams = ";
        assertEquals(List.of(), issues("invalid_number_sequence", lint(gr4j + "1, 2, 3, 4,\n")));
        assertEquals(1, issues("invalid_number_sequence", lint(gr4j + "1, 2,, 3, 4\n")).size());
        assertEquals(1, issues("invalid_number_sequence", lint(gr4j + "1, 2, 3, 4,,\n")).size());

        List<ValidationIssue> table = issues("invalid_table_values", lint("[table.t]\nvalues = 0, 0,, 1, 1\n"));
        assertEquals(1, table.size(), table.toString());
        assertTrue(table.get(0).getMessage().contains("Empty item 3"), table.get(0).getMessage());
        assertEquals(List.of(), issues("invalid_table_values", lint("[table.t]\nvalues = 0, 0, 1, 1,\n")));
    }

    @Test
    void aBareLineUnderKalixIsAnError() {
        List<ValidationIssue> unknown = issues("unknown_kalix_key", lint("[Kalix]\nversion = 0.0.1\nstop\n"));
        assertEquals(1, unknown.size(), unknown.toString());
        assertEquals(3, unknown.get(0).getLineNumber());
        assertTrue(unknown.get(0).getMessage().contains("'stop'"), unknown.get(0).getMessage());
    }

    @Test
    void aBareDataNameIsANoteThatItDeclaresAnInputWhateverIsOnDisk(@TempDir Path dir) throws IOException {
        Files.writeString(dir.resolve("Gauge"), "Date,Flow,FLOW\n2020-01-01,1,2\n");
        List<ValidationIssue> all =
            lint("[data]\nRain\nGauge\nmissing.csv\nflows = Wet\n./Gauge\n", dir.toFile());

        List<ValidationIssue> notes = issues("declared_input", all);
        assertEquals(List.of(2, 3), notes.stream().map(ValidationIssue::getLineNumber).toList(),
            "a name declares an input with or without a file of that name: " + all);
        assertEquals(ValidationRule.Severity.NOTE, notes.get(0).getSeverity());
        assertEquals("'Rain' declares an input to be supplied before a run; to read a file of that name, write './Rain'",
            notes.get(0).getMessage());

        List<ValidationIssue> missing = issues("file_not_found", all);
        assertEquals(List.of(4, 5), missing.stream().map(ValidationIssue::getLineNumber).toList(),
            "a path, and an aliased name, that name no file are still errors");
        // Only the line written as a path reads the file, so only it is checked as one
        assertEquals(List.of(6), issues("column_name_collision", all).stream().map(ValidationIssue::getLineNumber).toList(),
            all.toString());
    }

    @Test
    void aTableValuedPropertyHasNoEmptyPart() {
        String routing = "[node.r]\ntype = routing\nloc = 0, 0\npwl = ";
        assertEquals(List.of(), issues("invalid_string_format", lint(routing + "0, 0, 1, 1,\n")));
        List<ValidationIssue> empty = issues("invalid_string_format", lint(routing + "0, 0,, 1\n"));
        assertEquals(1, empty.size(), empty.toString());
        assertTrue(empty.get(0).getMessage().contains("Empty item 3"), empty.get(0).getMessage());
        for (String node : List.of("[node.l]\ntype = loss\nloc = 0, 0\ntable = ",
                                   "[node.s]\ntype = splitter\nloc = 0, 0\ntable = ",
                                   "[node.s]\ntype = storage\nloc = 0, 0\ndimensions = ",
                                   "[node.r]\ntype = routing\nloc = 0, 0\ndimensions = ")) {
            assertEquals(1, issues("invalid_string_format", lint(node + "0, 0,,\n")).size(), node);
        }
    }

    @Test
    void regulatedTakesOneOrTwoDifferentNames() {
        String conf = "[node.c]\ntype = confluence\nloc = 0, 0\nregulated = ";
        assertEquals(List.of(), issues("invalid_string_format", lint(conf + "a, b\n")));
        assertEquals(1, issues("invalid_string_format", lint(conf + "a, b, c\n")).size());
        List<ValidationIssue> twice = issues("invalid_string_format", lint(conf + "a, A\n"));
        assertEquals(1, twice.size(), twice.toString());
        assertTrue(twice.get(0).getMessage().contains("twice"), twice.get(0).getMessage());
    }

    @Test
    void aBareDataNameAndAnAliasOfTheSameNameInAnyCaseAreOneKey(@TempDir Path dir) throws IOException {
        Files.writeString(dir.resolve("x.csv"), "Date,Flow\n2020-01-01,1\n");
        List<ValidationIssue> dup = issues("duplicate_key", lint("[data]\nrain\nRAIN = x.csv\n", dir.toFile()));
        assertEquals(1, dup.size(), dup.toString());
        assertEquals(3, dup.get(0).getLineNumber(), "the later line is the duplicate, as the engine reports it");
    }

    @Test
    void anIndentedLineAfterABareDataPathIsAnEntryOfItsOwn(@TempDir Path dir) throws IOException {
        Files.writeString(dir.resolve("x.csv"), "Date,Flow\n2020-01-01,1\n");
        Files.writeString(dir.resolve("y.csv"), "Date,Flow\n2020-01-01,1\n");
        List<ValidationIssue> all = lint("[data]\nx.csv\n  y.csv\n", dir.toFile());
        assertEquals(List.of(), issues("file_not_found", all), all.toString());
    }

    @Test
    void dataEntriesFoldOnlyAsciiCase() {
        assertEquals(List.of(), issues("duplicate_key", lint("[data]\n./Ä.csv\n./ä.csv\n")));
        assertEquals(1, issues("duplicate_key", lint("[data]\n./a.csv\n./A.csv\n")).size());
    }

    @Test
    void inputAndConstantOutputsAreValidOutputReferences() {
        List<ValidationIssue> all = lint("[kalix]\nversion = 0.0.1\n\n[const]\nconst.k = 1\n\n"
            + "[outputs]\ndata.rain_csv.by_name.value\nData.rain_csv.by_index.1\nconst.k\nnod.a.dsflow\n"
            + "data.\ndata..x\ndata.a-b.x\nconst.\n");
        List<ValidationIssue> format = issues("invalid_output_reference", all);
        // A misspelt prefix, and entries the engine refuses for their layout
        assertEquals(List.of(11, 12, 13, 14, 15), format.stream().map(ValidationIssue::getLineNumber).toList(), all.toString());
    }

    @Test
    void anAliasWithNoPathIsReadAsTheBareName(@TempDir Path dir) throws IOException {
        Files.writeString(dir.resolve("gauge"), "Date,Flow\n2020-01-01,1\n");
        List<ValidationIssue> all = lint("[data]\nRain =\ngauge =\n", dir.toFile());
        List<ValidationIssue> notes = issues("declared_input", all);
        assertEquals(List.of(2, 3), notes.stream().map(ValidationIssue::getLineNumber).toList(), all.toString());
        assertTrue(notes.get(0).getMessage().startsWith("'Rain' declares an input"), notes.get(0).getMessage());
        assertEquals(List.of(), issues("file_not_found", all), "a declaration names no file");
    }

    @Test
    void anAliasedPathIsNeverADeclarationEvenWhenAnotherAliasSanitisesAlike(@TempDir Path dir) throws IOException {
        Files.writeString(dir.resolve("Wet"), "Date,Flow,FLOW\n2020-01-01,1,2\n");
        Files.writeString(dir.resolve("other.csv"), "Date,Flow\n2020-01-01,1\n");
        List<ValidationIssue> all = lint("[data]\na-b = Wet\na_b = other.csv\n", dir.toFile());
        assertEquals(List.of(), issues("declared_input", all), all.toString());
        // The aliased file is read, so its columns are checked
        assertEquals(List.of(2), issues("column_name_collision", all).stream().map(ValidationIssue::getLineNumber).toList(),
            all.toString());
    }

    @Test
    void aDeclarationDoesNotCollideWithAFileOfItsName(@TempDir Path dir) throws IOException {
        Files.writeString(dir.resolve("Rain"), "Date,x\n2020-01-01,1\n");
        Files.createDirectory(dir.resolve("d"));
        Files.writeString(dir.resolve("d").resolve("rain"), "Date,x\n2020-01-01,1\n");
        List<ValidationIssue> all = lint("[data]\nRain\n./d/rain\n", dir.toFile());
        // The bare line declares an input and reads no file, whatever is on disk
        assertEquals(List.of(), issues("input_name_collision", all), all.toString());
        assertEquals(List.of(2), issues("declared_input", all).stream().map(ValidationIssue::getLineNumber).toList());
    }

    @Test
    void aFolderIsNotADataFile(@TempDir Path dir) throws IOException {
        Files.createDirectory(dir.resolve("rain"));
        List<ValidationIssue> notes = issues("declared_input", lint("[data]\nrain\n", dir.toFile()));
        assertEquals(1, notes.size(), "a bare name is a declaration whatever is on disk");
    }

    @Test
    void theSchemaReadsANoteSeverity() {
        assertEquals(ValidationRule.Severity.NOTE,
            LinterSchema.loadDefault().getValidationRule("declared_input").getSeverity());
    }
}
