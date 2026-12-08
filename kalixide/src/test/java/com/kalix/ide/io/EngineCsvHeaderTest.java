package com.kalix.ide.io;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.io.StringReader;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

/** The column names the engine reads from a CSV header ({@code read_ts_records} in {@code src/io/csv_io.rs}). */
class EngineCsvHeaderTest {

    private static List<String> names(String content) throws IOException {
        return EngineCsvHeader.columnNames(new StringReader(content));
    }

    @Test
    void theFirstColumnIsTheDateAndTheRestAreSanitised() throws IOException {
        assertEquals(List.of("flow", "stage__m_"), names("Date,Flow, Stage (m) \n2020-01-01,1,2\n"));
    }

    @Test
    void cellsAreTrimmedAsRustTrimsThem() throws IOException {
        assertEquals(List.of("flow", "_flow"), names("Date,\u00A0Flow,\u0001Flow\n"));
    }

    @Test
    void aQuotedCellKeepsItsCommasDoubledQuotesAndLineBreaks() throws IOException {
        assertEquals(List.of("flow__ml", "a_b", "x_y"), names("Date,\"Flow, ML\",\"a\"\"b\",\"x\ny\"\n2020-01-01,1,2,3\n"));
    }

    @Test
    void aQuoteInsideACellIsJustAQuote() throws IOException {
        assertEquals(List.of("flow_12__a"), names("Date,Flow 12\" a\n2020-01-01,1\n"));
    }

    @Test
    void aHeaderlessFileHasNoNames() throws IOException {
        // The engine numbers its columns, and they are referred to by index
        for (String first : List.of("1889-01-01", "﻿1889-01-01", " 1889-01-01", "889-1-1", "+2020-01-01",
                                    "15/01/2020 09:00", "2020-01-01T00:00:00")) {
            assertEquals(List.of(), names(first + ",1,1\n"), first);
        }
        // A five-digit year with no sign, or a trailing space, makes the row a header
        for (String first : List.of("10000-01-01", "2020-01-01 ")) {
            assertEquals(List.of("flow"), names(first + ",Flow\n"), first);
        }
    }

    @Test
    void emptyLinesBeforeTheHeaderAreSkipped() throws IOException {
        assertEquals(List.of("flow"), names("\n\r\n\nDate,Flow\n2020-01-01,1\n"));
        assertEquals(List.of("flow"), names("﻿\nDate,Flow\n"));
        // A line of spaces is not empty: it is the header, and names no data column
        assertEquals(List.of(), names("  \nDate,Flow\n"));
    }

    @Test
    void aRecordEndsAtACarriageReturnAlone() throws IOException {
        assertEquals(List.of("flow"), names("Date,Flow\r2020-01-01,1\r"));
    }

    @Test
    void anEmptyFileHasNoNames() throws IOException {
        assertEquals(List.of(), names(""));
        assertEquals(List.of(), names("\n\n"));
    }

    @Test
    void anUnclosedQuoteStopsReadingAtTheLimit() {
        String header = "Date,\"Flow\n" + "2020-01-01,1\n".repeat(EngineCsvHeader.MAX_HEADER_CHARS / 13 + 1);
        assertThrows(IOException.class, () -> names(header));
    }

    @Test
    void anUnclosedQuoteInASmallFileIsUnreadable() {
        assertThrows(IOException.class, () -> names("Date,Flow,\"Rain\n2020-01-01,1,2\n"));
    }

    @Test
    void aHeaderOfExactlyTheLimitIsRead() throws IOException {
        String name = "f".repeat(EngineCsvHeader.MAX_HEADER_CHARS - "Date,".length());
        assertEquals(1, names("Date," + name + "\n2020-01-01,1\n").size());
        assertThrows(IOException.class, () -> names("Date," + name + "g\n"));
        assertThrows(IOException.class, () -> names("Date," + name + "g"), "with no line end after it");
    }

    @Test
    void aFileThatIsNotUtf8IsUnreadable(@TempDir Path dir) throws IOException {
        // A degree sign as Excel's Windows-1252 CSV writes it; the engine refuses the file
        File file = dir.resolve("temps.csv").toFile();
        Files.write(file.toPath(), "Date,Temp \u00B0C,Flow\n2020-01-01,1,2\n".getBytes(java.nio.charset.StandardCharsets.ISO_8859_1));
        assertThrows(IOException.class, () -> EngineCsvHeader.columnNames(file));
    }
}
