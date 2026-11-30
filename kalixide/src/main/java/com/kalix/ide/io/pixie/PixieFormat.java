package com.kalix.ide.io.pixie;

import java.util.Locale;
import java.util.zip.CRC32;

/** The constants of the Pixie file format ({@code docs/pixie-format.md}). */
public final class PixieFormat {

    /** The extension that names a Pixie file, lowercase with its dot. */
    public static final String EXTENSION = ".pxy";

    /** The extensions of the old Pixie pair, which the IDE does not read or write. */
    private static final String OLD_INDEX_EXTENSION = ".pxt";
    private static final String OLD_VALUES_EXTENSION = ".pxb";

    static final byte[] MAGIC = {'P', 'I', 'X', 'I', 'E', 0};
    static final int VERSION = 1;
    static final int HEADER_LENGTH = 20;

    static final int TAG_DEFINE = 1;
    static final int TAG_CHUNK = 2;
    static final int TAG_END = 3;

    /** Bytes of a chunk record before its block table: tag, start, step count, block count. */
    static final int CHUNK_FIXED_LENGTH = 17;
    /** Bytes of one block table entry: series number, codec id, length, CRC-32. */
    static final int TABLE_ENTRY_LENGTH = 13;

    /** The most steps one chunk may hold. It bounds what a reader allocates for a block. */
    public static final int MAX_CHUNK_STEPS = 1 << 24;

    private PixieFormat() {
    }

    /** True if {@code fileName} is named as a Pixie file. The test ignores case. */
    public static boolean isPixieName(String fileName) {
        return fileName.toLowerCase(Locale.ROOT).endsWith(EXTENSION);
    }

    /** True if {@code fileName} names either half of an old Pixie pair. The test ignores case. */
    public static boolean isOldPixieName(String fileName) {
        String lower = fileName.toLowerCase(Locale.ROOT);
        return lower.endsWith(OLD_INDEX_EXTENSION) || lower.endsWith(OLD_VALUES_EXTENSION);
    }

    /**
     * The message for an old Pixie pair named where the IDE reads data. It gives the
     * conversion to run, with the file's own name, as the engine's message does.
     */
    public static String oldPixieNotSupported(String fileName) {
        String base = fileName.substring(0, fileName.length() - OLD_INDEX_EXTENSION.length());
        return "'" + fileName + "' is in the old Pixie format (.pxt and .pxb), which is read only by "
            + "'kalix convert'. Convert it with: kalix convert " + base + OLD_INDEX_EXTENSION + " " + base + EXTENSION;
    }

    /** The message for an old Pixie pair named as a file to write. */
    public static final String OLD_PIXIE_NOT_WRITTEN =
        "The old Pixie format (.pxt and .pxb) can't be written. Save as .pxy, .csv, .csv.zip or .csv.gz.";

    static int crc32(byte[] bytes, int from, int length) {
        CRC32 crc = new CRC32();
        crc.update(bytes, from, length);
        return (int) crc.getValue();
    }
}
