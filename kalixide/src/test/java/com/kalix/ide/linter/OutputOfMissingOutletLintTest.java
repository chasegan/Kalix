package com.kalix.ide.linter;

import com.kalix.ide.linter.model.ValidationIssue;
import com.kalix.ide.linter.model.ValidationResult;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * ds_2 and above exist only where the model file defines them (ADR-0026 §2), so an
 * output of one that the node has no line for records nothing. The engine drops such
 * an [outputs] entry without a word and refuses it in an expression; the linter flags
 * both.
 */
class OutputOfMissingOutletLintTest {

    /** The default schema, linting on, no preference system involved. */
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

    private static List<ValidationIssue> issues(String model) {
        ValidationResult result = new ModelLinter(new EnabledSchemaManager()).validate(model, null);
        return result.getIssues().stream().filter(i -> i.getMessage().contains("has no ds_")).toList();
    }

    private static final String SPLITTER = """
            [node.split]
            type = splitter
            loc = 0, 0
            ds_1 = below
            %s
            [node.below]
            type = gauge
            loc = 0, 10

            [node.breakout]
            type = gauge
            loc = 10, 10

            [outputs]
            %s
            """;

    @Test
    void anOutputOfAnOutletTheNodeHasNoLineForIsFlagged() {
        List<ValidationIssue> found = issues(SPLITTER.formatted("", "node.split.ds_2\nnode.split.ds_2_order"));
        assertEquals(2, found.size(), found.toString());
        assertTrue(found.get(0).getMessage().contains("'split' has no ds_2"));
    }

    @Test
    void theSameOutputIsCleanWhereTheOutletIsDefined() {
        assertTrue(issues(SPLITTER.formatted("ds_2 = breakout\n", "node.split.ds_2\nnode.split.ds_2_order")).isEmpty());
    }

    @Test
    void theOutletsLineIsFoundWhateverItsCase() {
        assertTrue(issues(SPLITTER.formatted("DS_2 = breakout\n", "node.split.ds_2")).isEmpty());
    }

    @Test
    void ds1AndOutputsThatNameNoOutletAreNeverFlagged() {
        assertTrue(issues(SPLITTER.formatted("", "node.split.ds_1\nnode.split.dsflow\nnode.split.effluent")).isEmpty());
    }

    @Test
    void aForcedReleaseIsRecordedWithoutItsOutlet() {
        String model = """
                [node.dam]
                type = storage
                loc = 0, 0
                dimensions = 0, 0, 0, 0, 10, 1000, 0, 0,
                ds_3_force_release = 7

                [outputs]
                node.dam.ds_3_force_release
                node.dam.ds_3
                """;
        List<ValidationIssue> found = issues(model);
        assertEquals(1, found.size(), found.toString());
        assertTrue(found.get(0).getMessage().contains("no output 'ds_3'"));
    }

    @Test
    void aReferenceInAnExpressionIsFlaggedToo() {
        String model = """
                [node.split]
                type = splitter
                loc = 0, 0
                ds_1 = below

                [node.below]
                type = inflow
                loc = 0, 10
                inflow = node.split.ds_2[-1, 0]
                """;
        assertEquals(1, issues(model).size());
    }
}
