package com.kalix.ide.linter.validators;

import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.ValidationIssue;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.parsing.INIModelParser;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;

/** The column-collision check follows the file: it reads the headers again once the file changes. */
class FileValidatorColumnTest {

    private static final LinterSchema SCHEMA = LinterSchema.loadDefault();

    @TempDir
    Path dir;

    private static List<ValidationIssue> collisions(FileValidator validator, Path dir) {
        return collisions(validator, dir, "flows.csv");
    }

    private static List<ValidationIssue> collisions(FileValidator validator, Path dir, String entry) {
        ValidationResult result = new ValidationResult();
        validator.validate(INIModelParser.parse("[data]\n" + entry + "\n"), SCHEMA, result, dir.toFile());
        return result.getIssues().stream().filter(i -> "column_name_collision".equals(i.getRuleName())).toList();
    }

    @Test
    void aFileWithNoExtensionIsReadAsCsv() throws IOException {
        Files.writeString(dir.resolve("Flows"), "Date,Flow,FLOW\n2020-01-01,1,2\n");
        assertEquals(1, collisions(new FileValidator(0), dir, "./Flows").size());
        // Listed bare, the name declares an input, and the file is not read
        assertEquals(0, collisions(new FileValidator(0), dir, "Flows").size());
    }

    @Test
    void aChangedFileIsReadAgain() throws IOException {
        Path file = dir.resolve("flows.csv");
        Files.writeString(file, "Date,Flow,FLOW\n2020-01-01,1,2\n");
        FileValidator validator = new FileValidator(0);
        assertEquals(1, collisions(validator, dir).size());

        Files.writeString(file, "Date,Flow,Stage\n2020-01-01,1,2\n");
        file.toFile().setLastModified(file.toFile().lastModified() + 10_000);
        assertEquals(0, collisions(validator, dir).size());
    }

    @Test
    void withinTheCacheTimeoutTheFileIsNotLookedAtAgain() throws IOException {
        Path file = dir.resolve("flows.csv");
        Files.writeString(file, "Date,Flow,FLOW\n2020-01-01,1,2\n");
        FileValidator validator = new FileValidator(60_000);
        assertEquals(1, collisions(validator, dir).size());

        Files.writeString(file, "Date,Flow,Stage\n2020-01-01,1,2\n");
        file.toFile().setLastModified(file.toFile().lastModified() + 10_000);
        assertEquals(1, collisions(validator, dir).size(), "the cached answer stands until the timeout");
    }

    @Test
    void aHeaderlessFileHasNoNamesToCollide() throws IOException {
        Files.writeString(dir.resolve("flows.csv"), "1889-01-01,0,0\n1889-01-02,0,0\n");
        assertEquals(0, collisions(new FileValidator(0), dir).size());
        Files.writeString(dir.resolve("flows.csv"), "15/01/2020 09:00,0,0\n");
        assertEquals(0, collisions(new FileValidator(0), dir).size());
    }

    @Test
    void aQuotedHeaderKeepsItsCommas() throws IOException {
        Files.writeString(dir.resolve("flows.csv"), "Date,\"Flow, ML\",\"Flow, GL\"\n2020-01-01,1,2\n");
        assertEquals(0, collisions(new FileValidator(0), dir).size());
        Files.writeString(dir.resolve("flows.csv"), "Date,\"Flow A\",Flow_a\n2020-01-01,1,2\n");
        assertEquals(1, collisions(new FileValidator(0), dir).size());
    }

    @Test
    void aDateFirstCellIsFoundAsTheEngineFindsIt() throws IOException {
        // A byte order mark, a leading space and a short year: the engine reads each as headerless
        for (String first : List.of("\uFEFF1889-01-01", " 1889-01-01", "889-1-1", "+2020-01-01")) {
            Files.writeString(dir.resolve("flows.csv"), first + ",1,1\n");
            assertEquals(0, collisions(new FileValidator(0), dir).size(), first);
        }
        // A five-digit year with no sign, or a trailing space, makes the row a header
        for (String first : List.of("10000-01-01", "2020-01-01 ")) {
            Files.writeString(dir.resolve("flows.csv"), first + ",Flow,FLOW\n");
            assertEquals(1, collisions(new FileValidator(0), dir).size(), first);
        }
    }

    @Test
    void aQuoteInsideACellIsJustAQuote() throws IOException {
        Files.writeString(dir.resolve("flows.csv"), "Date,Flow 12\" a,flow 12\" A\n2020-01-01,1,2\n");
        assertEquals(1, collisions(new FileValidator(0), dir).size());
    }
}
