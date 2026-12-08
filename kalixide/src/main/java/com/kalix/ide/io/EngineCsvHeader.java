package com.kalix.ide.io;

import com.kalix.ide.utils.EngineNames;

import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.Reader;
import java.nio.charset.CharsetDecoder;
import java.nio.charset.CodingErrorAction;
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

    /**
     * The most characters of the first record read, separators included. A longer one is unreadable
     * here. A gridded export with 60,000 columns has a header of about 1 MiB.
     */
    static final int MAX_HEADER_CHARS = 8 << 20;

    /** The sanitised column names of a CSV or compressed CSV file, data columns only. */
    public static List<String> columnNames(File file) throws IOException {
        // Bytes that are not UTF-8 are an error, as the engine refuses them, and not replaced.
        // Excel's plain "CSV (Comma delimited)" writes Windows-1252, which the engine does not read.
        CharsetDecoder utf8 = StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT);
        InputStream in = CompressedCsvFormat.openDecompressed(file);
        try (Reader reader = new BufferedReader(new InputStreamReader(in, utf8))) {
            return columnNames(reader);
        }
    }

    /** As {@link #columnNames(File)}, for content already open and buffered. The caller owns the reader. */
    public static List<String> columnNames(Reader reader) throws IOException {
        List<String> cells = firstRecord(reader);
        List<String> names = new ArrayList<>();
        if (cells.isEmpty() || DATE.matcher(cells.get(0).stripLeading()).matches()) {
            return names;
        }
        for (int i = 1; i < cells.size(); i++) {
            String name = EngineNames.sanitize(trim(cells.get(i)));
            if (!name.isEmpty()) {
                names.add(name);
            }
        }
        return names;
    }

    /** As Rust's {@code str::trim}, which strips Unicode White_Space: a no-break space, but no control character but tab to carriage return. */
    static String trim(String cell) {
        int from = 0;
        int to = cell.length();
        while (from < to && isRustWhitespace(cell.charAt(from))) {
            from++;
        }
        while (to > from && isRustWhitespace(cell.charAt(to - 1))) {
            to--;
        }
        return cell.substring(from, to);
    }

    private static boolean isRustWhitespace(char c) {
        return c == '\u0085' || c == '\u00A0' || c == '\u2007' || c == '\u202F'
            || (Character.isWhitespace(c) && (c < '\u001C' || c > '\u001F'));
    }

    /**
     * The cells of the first record, as the csv crate reads it: a byte order mark and empty
     * lines before it are skipped, a record ends at {@code \n} or {@code \r}, and a quote opens
     * a cell only at its start. A quoted cell may hold commas, doubled quotes and line breaks.
     *
     * @throws IOException past {@link #MAX_HEADER_CHARS}, as an unclosed quote would otherwise
     *                     read the whole file, and at the end of the file inside a quote, which the
     *                     engine refuses
     */
    static List<String> firstRecord(Reader reader) throws IOException {
        List<String> cells = new ArrayList<>();
        int c = reader.read();
        if (c == '\uFEFF') {
            c = reader.read(); // a byte order mark, as Excel's "CSV UTF-8" writes
        }
        while (c == '\n' || c == '\r') {
            c = reader.read();
        }
        if (c < 0) {
            return cells;
        }
        StringBuilder cell = new StringBuilder();
        boolean quoted = false;
        int done = 0; // the characters of the cells before this one, with their separators
        for (; c >= 0; c = reader.read()) {
            if (done + cell.length() > MAX_HEADER_CHARS) {
                throw new IOException("The first record is longer than " + MAX_HEADER_CHARS + " characters");
            }
            if (quoted) {
                if (c != '"') {
                    cell.append((char) c);
                    continue;
                }
                int next = reader.read();
                if (next == '"') {
                    cell.append('"');
                    continue;
                }
                quoted = false;
                c = next; // the character after the closing quote, read as outside one
                if (c < 0) {
                    break;
                }
            }
            if (c == '"' && cell.length() == 0) {
                quoted = true;
            } else if (c == ',') {
                done += cell.length() + 1;
                cells.add(cell.toString());
                cell.setLength(0);
            } else if (c == '\n' || c == '\r') {
                break;
            } else {
                cell.append((char) c);
            }
        }
        if (quoted) {
            throw new IOException("A quote in the first record is never closed");
        }
        if (done + cell.length() > MAX_HEADER_CHARS) {
            throw new IOException("The first record is longer than " + MAX_HEADER_CHARS + " characters");
        }
        cells.add(cell.toString());
        return cells;
    }
}
