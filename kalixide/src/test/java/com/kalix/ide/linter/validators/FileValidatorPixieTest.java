package com.kalix.ide.linter.validators;

import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.ValidationIssue;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.parsing.INIModelParser;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * A Pixie file ({@code .pxy}) is checked like any other input. The old Pixie pair
 * ({@code .pxt} and {@code .pxb}) gets its own message, because the engine refuses it at
 * load time and the modeller should see that in the editor, not as a failed run.
 */
class FileValidatorPixieTest {

    private static final String SCHEMA_JSON = """
            {
              "version": "0.0.1",
              "sections": {
                "data": { "required": false, "validation": "file_paths" }
              },
              "validation_rules": {
                "file_paths": {
                  "severity": "error",
                  "description": "All input file paths must exist",
                  "check": "file_exists"
                }
              }
            }
            """;

    private static LinterSchema loadSchema(Path dir) throws Exception {
        Path schemaFile = dir.resolve("schema.json");
        Files.writeString(schemaFile, SCHEMA_JSON);
        return LinterSchema.loadFromFile(schemaFile);
    }

    /** Runs the validator over a `[data]` section naming a single file. */
    private static List<ValidationIssue> validate(Path dir, String dataEntry) throws Exception {
        LinterSchema schema = loadSchema(dir);
        INIModelParser.ParsedModel model =
                INIModelParser.parse("[data]\n" + dataEntry + "\n");
        ValidationResult result = new ValidationResult();
        new FileValidator().validate(model, schema, result, dir.toFile());
        return result.getIssues();
    }

    @Test
    void aPixieFileThatExistsIsAccepted(@TempDir Path dir) throws Exception {
        Files.writeString(dir.resolve("climate.pxy"), "any bytes; the linter checks existence only");
        assertEquals(List.of(), validate(dir, "climate.pxy"));
    }

    @Test
    void aMissingPixieFileIsReportedAsMissing(@TempDir Path dir) throws Exception {
        List<ValidationIssue> issues = validate(dir, "climate.pxy");

        assertEquals(1, issues.size());
        assertEquals("file_not_found", issues.get(0).getRuleName());
    }

    /** Either half of the old pair is reported by its format, whether or not it is there. */
    @Test
    void theOldPairIsReportedWithTheConversion(@TempDir Path dir) throws Exception {
        Files.writeString(dir.resolve("climate.pxt"), "index");
        Files.writeString(dir.resolve("climate.pxb"), "values");

        for (String entry : List.of("climate.pxt", "climate.pxb", "absent.pxt")) {
            List<ValidationIssue> issues = validate(dir, entry);

            assertEquals(1, issues.size(), entry);
            assertEquals("old_pixie_format", issues.get(0).getRuleName());
            assertTrue(issues.get(0).getMessage().contains("kalix convert"), issues.get(0).getMessage());
        }
    }

    @Test
    void csvSourcesAreUnaffected(@TempDir Path dir) throws Exception {
        Files.writeString(dir.resolve("climate.csv"), "date,value\n");
        assertEquals(List.of(), validate(dir, "climate.csv"));
    }
}
