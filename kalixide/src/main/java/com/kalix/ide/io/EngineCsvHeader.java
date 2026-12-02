package com.kalix.ide.io;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/**
 * The column names of a CSV input as the engine reads them ({@code read_ts_records} in
 * {@code src/io/csv_io.rs}): the first record split on commas with quotes honoured, and no
 * names at all when its first cell is a date, since the engine then numbers the columns.
 * Names come back sanitised, as a {@code data.*} reference matches them.
 */
public final class EngineCsvHeader {

    // The date shapes of the engine's date_string_to_u64_flexible; a year is 1-4 digits, or any with a sign, as chrono's %Y
    private static final String HMS = "\\d{1,2}:\\d{1,2}:\\d{1,2}";
    private static final String HM_OPT_S = "\\d{1,2}:\\d{1,2}(:\\d{1,2})?";
    private static final String YEAR = "(?:\\d{1,4}|[+-]\\d+)";
    private static final Pattern DATE = Pattern.compile((
        "Y-\\d{1,2}-\\d{1,2}"
            + "|Y-\\d{1,2}-\\d{1,2}[Tt]" + HMS + "(\\.\\d+)?"
            + "|Y-\\d{1,2}-\\d{1,2} " + HM_OPT_S
            + "|\\d{1,2}/\\d{1,2}/Y( " + HM_OPT_S + ")?"
            + "|Y/\\d{1,2}/\\d{1,2}( " + HM_OPT_S + ")?"
            + "|\\d{1,2}-\\d{1,2}-Y").replace("Y", YEAR));

    private EngineCsvHeader() {
    }

    /** The sanitised column names of a CSV or compressed CSV file, data columns only. */
    public static List<String> columnNames(File file) throws IOException {
        InputStream in = CompressedCsvFormat.isCompressedCsv(file.getName())
            ? CompressedCsvFormat.openDecompressed(file)
            : new FileInputStream(file);
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            return columnNames(reader);
        }
    }

    /** As {@link #columnNames(File)}, for content already open. The caller owns the reader. */
    public static List<String> columnNames(BufferedReader reader) throws IOException {
        List<String> cells = firstRecord(reader);
        List<String> names = new ArrayList<>();
        if (cells.isEmpty() || DATE.matcher(cells.get(0).stripLeading()).matches()) {
            return names;
        }
        for (int i = 1; i < cells.size(); i++) {
            String name = DataSourceHeaderReader.cleanseName(cells.get(i));
            if (!name.isEmpty()) {
                names.add(name);
            }
        }
        return names;
    }

    /** The cells of the first record; a quoted cell may hold commas, doubled quotes and line breaks. */
    static List<String> firstRecord(BufferedReader reader) throws IOException {
        List<String> cells = new ArrayList<>();
        String line = reader.readLine();
        if (line == null || line.isBlank()) {
            return cells;
        }
        if (line.startsWith("\uFEFF")) {
            line = line.substring(1); // a byte order mark, as Excel's "CSV UTF-8" writes
        }
        StringBuilder cell = new StringBuilder();
        boolean quoted = false;
        int i = 0;
        while (true) {
            if (i == line.length()) {
                if (!quoted) {
                    break;
                }
                String next = reader.readLine();
                if (next == null) {
                    break;
                }
                cell.append('\n');
                line = next;
                i = 0;
                continue;
            }
            char c = line.charAt(i++);
            if (quoted) {
                if (c == '"' && i < line.length() && line.charAt(i) == '"') {
                    cell.append('"');
                    i++;
                } else if (c == '"') {
                    quoted = false;
                } else {
                    cell.append(c);
                }
            } else if (c == '"' && cell.length() == 0) {
                quoted = true; // a quote opens a cell only at its start, as in the engine's reader
            } else if (c == ',') {
                cells.add(cell.toString());
                cell.setLength(0);
            } else {
                cell.append(c);
            }
        }
        cells.add(cell.toString());
        return cells;
    }
}
