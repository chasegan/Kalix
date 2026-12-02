package com.kalix.ide.parametersheet;

import com.kalix.ide.linter.parsing.INIModelParser;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * The parameter sheet reads keys and types in any case, and an edit keeps the key as
 * it is written.
 */
class ParameterSheetTableModelCaseTest {

    private static final String MODEL = """
        [Node.Dam]
        Type = Storage
        Initial_Volume = 5

        [node.weir]
        type = storage
        initial_volume = 6
        """;

    @Test
    void typesInAnyCaseAreOneType() {
        INIModelParser.ParsedModel model = INIModelParser.parse(MODEL);
        assertEquals(List.of("storage"), ParameterSheetTableModel.collectNodeTypes(model.getNodes()));
    }

    @Test
    void anEditedValueKeepsItsKeyAsWrittenAndNamesTheSectionFolded() {
        INIModelParser.ParsedModel model = INIModelParser.parse(MODEL);
        ParameterSheetTableModel table = new ParameterSheetTableModel();
        table.populate(model.getNodes(), "STORAGE", null);
        assertEquals(2, table.getRowCount());
        assertEquals("initial_volume", table.getColumnName(2), "one column for both spellings");

        table.setValueAt("7", 0, 2);
        ParameterSheetTableModel.CellChange change = table.getDirtyChanges().get(0);
        assertEquals("Initial_Volume", change.propertyKey);
        assertEquals("node.dam", change.sectionName);
        assertEquals(3, change.originalLineNumber);
    }
}
