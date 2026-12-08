package com.kalix.ide.linter.validators;

import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.parsing.INIModelParser;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Unit tests for CropSectionValidator ([crop.*] sections). The rules mirror
 * the engine's load-time validation in src/hydrology/crop.rs.
 */
class CropSectionValidatorTest {

    private CropSectionValidator validator;

    @BeforeEach
    void setUp() {
        validator = new CropSectionValidator();
    }

    @Test
    @DisplayName("Well-formed crops should produce no issues")
    void testValidCrops() {
        assertNoIssues("""
            [crop.cotton]
            root_depth = 900
            initial_root_depth = 200
            p = 0.65
            kcb = Day, Kcb,
                 0,   0.15,
                 70,  1.15,
                 180, 0.5,
            season_len = 180

            [crop.fallow]
            root_depth = 600
            kcb = 0
            """);
    }

    @Test
    @DisplayName("Invalid crop names should be flagged")
    void testInvalidCropName() {
        assertHasIssue("[crop.1cotton]\nroot_depth = 900\nkcb = 1\n", "Invalid crop name");
        assertHasIssue("[crop.a.b]\nroot_depth = 900\nkcb = 1\n", "Invalid crop name");
    }

    @Test
    @DisplayName("A crop name may be written in upper case and is referred to in any case")
    void testUpperCaseCropName() {
        assertNoIssues("[Crop.Cotton]\nroot_depth = 900\nkcb = 1\n"
            + "[node.f]\ntype = field\nfallow = COTTON\ncrop_1 = cotton\ncrop_1_plant = 0\n");
    }

    @Test
    @DisplayName("Missing required properties should be flagged")
    void testMissingProperties() {
        assertHasIssue("[crop.cotton]\nkcb = 1\n", "has no 'root_depth'");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\n", "has no 'kcb'");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\nkc = 1\n", "has 'kc', a single coefficient");
        assertNoIssues("[crop.cotton]\nroot_depth = 900\nkcb = 0, 0.15, 60, 1.1, 180, 0.5\n");
    }

    @Test
    @DisplayName("Bad values should be flagged")
    void testBadValues() {
        assertHasIssue("[crop.cotton]\nroot_depth = 0\nkcb = 1\n", "root_depth must be a positive number");
        assertHasIssue("[crop.cotton]\nroot_depth = deep\nkcb = 1\n", "root_depth must be a positive number");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\np = 1\nkcb = 1\n", "p must be at least 0 and less than 1");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\nkcb = -1\n", "kcb must be a non-negative number");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\nkcb = 1\nseason_len = 0\n", "season_len must be a whole number of days");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\nkcb = 1\nseason_len = 90.5\n", "season_len must be a whole number of days");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\nkcb = 1\nyield = 2\n", "Unexpected property 'yield'");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\ninitial_root_depth = 0\nkcb = 1\n", "initial_root_depth must be a positive number");
        assertHasIssue("[crop.cotton]\nroot_depth = 900\ninitial_root_depth = 900\nkcb = 1\n", "initial_root_depth must be less than root_depth");
    }

    @Test
    @DisplayName("kc table errors should be flagged")
    void testKcTableErrors() {
        assertTrue(CropSectionValidator.checkKc("c", "0, 0.3, 30").stream().anyMatch(e -> e.contains("even number")));
        assertTrue(CropSectionValidator.checkKc("c", "0, 0.3, 30, 0.5, 20, 1").stream().anyMatch(e -> e.contains("must increase")));
        assertTrue(CropSectionValidator.checkKc("c", "-1, 0.3, 30, 0.5").stream().anyMatch(e -> e.contains("non-negative")));
        assertTrue(CropSectionValidator.checkKc("c", "0, -0.3, 30, 0.5").stream().anyMatch(e -> e.contains("non-negative")));
        assertTrue(CropSectionValidator.checkKc("c", "Day, 0.3, 30, 0.5").stream().anyMatch(e -> e.contains("two-label header")));
        assertTrue(CropSectionValidator.checkKc("c", "Day, Kcb").stream().anyMatch(e -> e.contains("no data rows")));
        assertTrue(CropSectionValidator.checkKc("c", "").stream().anyMatch(e -> e.contains("is empty")));
    }

    @Test
    @DisplayName("Well-formed kc should produce no errors")
    void testGoodKc() {
        assertTrue(CropSectionValidator.checkKc("c", "0.95").isEmpty());
        assertTrue(CropSectionValidator.checkKc("c", "0, 0.3, 30, 0.5, 90, 1.1,").isEmpty(), "trailing comma tolerated");
        assertTrue(CropSectionValidator.checkKc("c", "Day, Kcb, 0, 0.3, 30, 0.5").isEmpty());
        assertTrue(CropSectionValidator.checkKc("c", "10, 0.5").isEmpty(), "one row is a constant");
    }

    @Test
    @DisplayName("A field's fallow and crop slots must name declared crops, and slots must be complete and unbroken")
    void testFieldCropReferences() {
        String crops = "[crop.bare]\nroot_depth = 500\nkcb = 0\n\n[crop.cotton]\nroot_depth = 900\nkcb = 1\n\n";
        assertNoIssues(crops + "[node.f]\ntype = field\nloc = 0, 0\narea = 1\navailable_water = 100\ntew = 20\nrew = 8\nfallow = bare\ncrop_1 = cotton\ncrop_1_plant = 1\n");
        assertHasIssue(crops + "[node.f]\ntype = field\nloc = 0, 0\nfallow = lucerne\n", "No crop 'lucerne' is declared for the fallow");
        assertHasIssue(crops + "[node.f]\ntype = field\nloc = 0, 0\nfallow = bare\ncrop_1 = lucerne\ncrop_1_plant = 1\n", "No crop 'lucerne' is declared for crop_1");
        assertHasIssue(crops + "[node.f]\ntype = field\nloc = 0, 0\nfallow = bare\ncrop_1 = cotton\ncrop_1_order = 5\n", "crop_1 needs crop_1_plant");
        assertHasIssue(crops + "[node.f]\ntype = field\nloc = 0, 0\nfallow = bare\ncrop_2 = cotton\ncrop_2_plant = 1\n", "has crop_2 but no crop_1");
        assertHasIssue(crops + "[node.f]\ntype = field\nloc = 0, 0\nfallow = bare\ncrop_1_plant = 1\n", "crop_1 properties but no crop_1 = <crop>");
    }

    @Test
    @DisplayName("Crop property keys are read regardless of case, as the engine reads them")
    void testKeyCase() {
        assertNoIssues("[crop.cotton]\nRoot_Depth = 900\nKCB = 1\n");
    }

    private ValidationResult run(String ini) {
        INIModelParser.ParsedModel model = INIModelParser.parse(ini);
        ValidationResult result = new ValidationResult();
        validator.validate(model, null, result, null);
        return result;
    }

    private void assertNoIssues(String ini) {
        ValidationResult result = run(ini);
        assertTrue(result.getIssues().isEmpty(), "Expected no issues, got: " + result.getIssues());
    }

    private void assertHasIssue(String ini, String expectedMessage) {
        ValidationResult result = run(ini);
        boolean found = result.getIssues().stream().anyMatch(issue -> issue.getMessage().contains(expectedMessage));
        assertTrue(found, "Expected an issue containing '" + expectedMessage + "', got: " + result.getIssues());
    }
}
