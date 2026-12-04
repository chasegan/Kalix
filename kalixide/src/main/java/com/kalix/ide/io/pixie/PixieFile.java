package com.kalix.ide.io.pixie;

import java.io.BufferedInputStream;
import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Optional;
import java.util.OptionalLong;
import java.util.Set;

/**
 * A Pixie file ({@code .pxy}) whose records have been walked. {@link #open} reads the records
 * once and notes where each series' blocks are. Values are read only when a series is asked
 * for, so one series can be taken from a large file without reading the rest.
 *
 * <p>The format is {@code docs/pixie-format.md}; the engine's reader is
 * {@code src/io/pixie/reader.rs}. An instance is immutable and describes the file as it was
 * when opened.
 */
public final class PixieFile {

    /** The range of times the IDE's series can hold: they keep epoch milliseconds in a long. */
    private static final long EARLIEST_SECONDS = Long.MIN_VALUE / 1000;
    private static final long LATEST_SECONDS = Long.MAX_VALUE / 1000;

    /** Where one block is, and how to read it. */
    private record Block(long offset, int length, int crc, int codecId, int steps) {
    }

    /** One series of a Pixie file, as the records describe it. */
    public static final class Series {
        private final String name;
        private long startSeconds;
        /** Where the series' next chunk must start. Meaningful once it has a start. */
        private long endSeconds;
        private boolean hasStart;
        private int length;
        private final List<Block> blocks = new ArrayList<>();

        private Series(String name) {
            this.name = name;
        }

        public String name() {
            return name;
        }

        /** Timestamp of the first value in seconds since 1970-01-01T00:00:00Z, or empty for an empty series. */
        public OptionalLong startSeconds() {
            return hasStart ? OptionalLong.of(startSeconds) : OptionalLong.empty();
        }

        /** The number of values. */
        public int length() {
            return length;
        }

        /** Bytes the series' blocks take in the file. */
        public long storedBytes() {
            long total = 0;
            for (Block block : blocks) {
                total += block.length;
            }
            return total;
        }

        /** The number of blocks the series is stored in, which is the number of chunks that hold it. */
        int blockCount() {
            return blocks.size();
        }

        /** The codec ids the series' blocks use, each once, in order of first use. */
        public Set<Integer> codecIds() {
            Set<Integer> ids = new LinkedHashSet<>();
            for (Block block : blocks) {
                ids.add(block.codecId);
            }
            return ids;
        }
    }

    private final File file;
    private final long stepSeconds;
    private final List<Series> series;
    private final long incompleteBytes;

    private PixieFile(File file, long stepSeconds, List<Series> series, long incompleteBytes) {
        this.file = file;
        this.stepSeconds = stepSeconds;
        this.series = Collections.unmodifiableList(series);
        this.incompleteBytes = incompleteBytes;
    }

    /**
     * The bytes at the end of the file that are part of a record and were left out, or 0.
     * A file has them when its writer was stopped while it was writing a record.
     */
    public long incompleteBytes() {
        return incompleteBytes;
    }

    public File file() {
        return file;
    }

    /** The step size of every series in the file, in seconds. 0 means unknown. */
    public long stepSeconds() {
        return stepSeconds;
    }

    /** The series, in the order they are defined. A series' number is its position here. */
    public List<Series> series() {
        return series;
    }

    /** Reads the records of one file in order, tracking the offset for messages. */
    private static final class Walk {
        private final File file;
        private final DataInputStream in;
        private final long fileLength;
        private long offset;
        /** Set when a record is found to run past the end of the file. */
        private boolean endsInsideARecord;

        Walk(File file, DataInputStream in, long fileLength) {
            this.file = file;
            this.in = in;
            this.fileLength = fileLength;
        }

        PixieFormatException invalid(long at, String what) {
            return new PixieFormatException("'" + file + "' at byte " + at + ": " + what);
        }

        PixieFormatException endsInside(long recordStart) {
            endsInsideARecord = true;
            return invalid(recordStart, "the file ends inside this record");
        }

        ByteBuffer take(long length, long recordStart) throws IOException {
            // Checked before allocating, so a damaged length cannot ask for more than the file holds.
            if (length > fileLength - offset) {
                throw endsInside(recordStart);
            }
            if (length > Integer.MAX_VALUE - 8) {
                throw invalid(recordStart, "a record of " + length + " bytes is too long for the IDE to hold");
            }
            byte[] bytes = new byte[(int) length];
            in.readFully(bytes);
            offset += length;
            return ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
        }

        void skip(long length) throws IOException {
            long remaining = length;
            while (remaining > 0) {
                long skipped = in.skip(remaining);
                if (skipped <= 0) {
                    in.readByte(); // throws at the end of the file
                    skipped = 1;
                }
                remaining -= skipped;
            }
            offset += length;
        }
    }

    /** Opens {@code file} and walks its records. No values are read. */
    public static PixieFile open(File file) throws IOException {
        long fileLength = file.length();
        try (DataInputStream in = new DataInputStream(new BufferedInputStream(new FileInputStream(file), 1 << 16))) {
            Walk walk = new Walk(file, in, fileLength);
            if (fileLength < PixieFormat.HEADER_LENGTH) {
                throw walk.invalid(0, "the file is too short to be a Pixie file");
            }
            ByteBuffer header = walk.take(PixieFormat.HEADER_LENGTH, 0);
            for (int i = 0; i < PixieFormat.MAGIC.length; i++) {
                if (header.get(i) != PixieFormat.MAGIC[i]) {
                    throw walk.invalid(0, "this is not a Pixie file");
                }
            }
            int version = header.getShort(6) & 0xFFFF;
            if (version != PixieFormat.VERSION) {
                throw walk.invalid(6, "Pixie format version " + version + " is not known to this version of Kalix");
            }
            if (PixieFormat.crc32(header.array(), 0, 16) != header.getInt(16)) {
                throw walk.invalid(0, "the header's checksum does not match");
            }
            long stepSeconds = header.getLong(8);
            if (stepSeconds < 0) {
                throw walk.invalid(8, "the step size is beyond what the IDE can hold");
            }

            List<Series> series = new ArrayList<>();
            // The records run to the end of the file. A file that stops after a whole
            // record is valid. A file that stops inside a record was cut off while that
            // record was being written: the whole records before it are read, and the
            // part record is counted and left out.
            long wholeLength = walk.offset;
            while (walk.offset < fileLength) {
                long recordStart = walk.offset;
                try {
                    int tag = walk.take(1, recordStart).get(0) & 0xFF;
                    switch (tag) {
                        case PixieFormat.TAG_DEFINE -> series.add(readDefine(walk, recordStart));
                        case PixieFormat.TAG_CHUNK -> readChunk(walk, recordStart, series, stepSeconds);
                        default -> throw walk.invalid(recordStart, "unknown record tag " + tag);
                    }
                } catch (PixieFormatException refusal) {
                    if (!walk.endsInsideARecord) {
                        throw refusal;
                    }
                    break;
                }
                wholeLength = walk.offset;
            }
            return new PixieFile(file, stepSeconds, series, fileLength - wholeLength);
        }
    }

    private static Series readDefine(Walk walk, long recordStart) throws IOException {
        ByteBuffer lengthField = walk.take(4, recordStart);
        long nameLength = lengthField.getInt(0) & 0xFFFFFFFFL;
        ByteBuffer name = walk.take(nameLength, recordStart);
        int crc = walk.take(4, recordStart).getInt(0);

        ByteBuffer checked = ByteBuffer.allocate(5 + (int) nameLength);
        checked.put((byte) PixieFormat.TAG_DEFINE).put(lengthField.array()).put(name.array());
        if (PixieFormat.crc32(checked.array(), 0, checked.capacity()) != crc) {
            throw walk.invalid(recordStart, "a define record's checksum does not match");
        }
        try {
            String decoded = StandardCharsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(name.array()))
                .toString();
            return new Series(decoded);
        } catch (CharacterCodingException e) {
            throw walk.invalid(recordStart, "a series name is not valid UTF-8");
        }
    }

    private static void readChunk(Walk walk, long recordStart, List<Series> series, long stepSeconds)
            throws IOException {
        ByteBuffer fixed = walk.take(PixieFormat.CHUNK_FIXED_LENGTH - 1, recordStart);
        long start = fixed.getLong(0);
        long steps = fixed.getInt(8) & 0xFFFFFFFFL;
        long blockCount = fixed.getInt(12) & 0xFFFFFFFFL;
        // A series appears once at most, so the count is bounded by the series
        // defined. This also bounds the table read below.
        if (blockCount == 0 || blockCount > series.size()) {
            throw walk.invalid(recordStart,
                "a chunk has " + blockCount + " blocks with " + series.size() + " series defined");
        }
        ByteBuffer table = walk.take(blockCount * PixieFormat.TABLE_ENTRY_LENGTH, recordStart);
        int crc = walk.take(4, recordStart).getInt(0);
        ByteBuffer checked = ByteBuffer.allocate(PixieFormat.CHUNK_FIXED_LENGTH + table.capacity());
        checked.put((byte) PixieFormat.TAG_CHUNK).put(fixed.array()).put(table.array());
        if (PixieFormat.crc32(checked.array(), 0, checked.capacity()) != crc) {
            throw walk.invalid(recordStart, "a chunk record's checksum does not match");
        }
        if (steps == 0 || steps > PixieFormat.MAX_CHUNK_STEPS) {
            throw walk.invalid(recordStart,
                "a chunk has " + steps + " steps, outside 1 to " + PixieFormat.MAX_CHUNK_STEPS);
        }

        // The same limit the writer holds: the chunk's end is a timestamp.
        long end;
        try {
            end = Math.addExact(start, Math.multiplyExact(steps, stepSeconds));
        } catch (ArithmeticException e) {
            throw walk.invalid(recordStart, "a chunk ends beyond the range of a timestamp");
        }

        // The blocks follow the table. This is checked before the table is taken up,
        // so a chunk the file ends inside adds nothing to a series.
        long blocksLength = 0;
        for (int entry = 0; entry < blockCount; entry++) {
            blocksLength += table.getInt(entry * PixieFormat.TABLE_ENTRY_LENGTH + 5) & 0xFFFFFFFFL;
        }
        if (blocksLength > walk.fileLength - walk.offset) {
            throw walk.endsInside(recordStart);
        }
        // The IDE's own limit comes after the check above, so a chunk the file ends
        // inside is left out here as it is by the engine.
        if (start < EARLIEST_SECONDS || end > LATEST_SECONDS) {
            throw walk.invalid(recordStart, "a chunk's dates are beyond what the IDE can show");
        }

        long blockOffset = walk.offset;
        long previous = -1;
        for (int entry = 0; entry < blockCount; entry++) {
            int at = entry * PixieFormat.TABLE_ENTRY_LENGTH;
            long number = table.getInt(at) & 0xFFFFFFFFL;
            int codecId = table.get(at + 4) & 0xFF;
            long length = table.getInt(at + 5) & 0xFFFFFFFFL;
            int blockCrc = table.getInt(at + 9);
            if (number <= previous) {
                throw walk.invalid(recordStart, "series " + number + " is out of order in a chunk");
            }
            previous = number;
            if (number >= series.size()) {
                throw walk.invalid(recordStart, "a chunk refers to series " + number + ", which is not defined");
            }
            Series one = series.get((int) number);
            if (!one.hasStart) {
                one.startSeconds = start;
                one.hasStart = true;
            } else if (stepSeconds == 0) {
                throw walk.invalid(recordStart,
                    "series '" + one.name + "' has more than one value and the step size is unknown");
            } else if (one.endSeconds != start) {
                throw walk.invalid(recordStart,
                    "a chunk for series '" + one.name + "' does not continue from the previous one");
            }
            if (stepSeconds == 0 && steps != 1) {
                throw walk.invalid(recordStart, "a chunk has more than one step and the step size is unknown");
            }
            if (length > Integer.MAX_VALUE - 8 || (long) one.length + steps > Integer.MAX_VALUE - 8) {
                throw walk.invalid(recordStart, "series '" + one.name + "' is too long for the IDE to hold");
            }
            Optional<PixieCodec> codec = PixieCodec.byId(codecId);
            if (codec.isPresent() && length < codec.get().minBlockLength(steps)) {
                throw walk.invalid(recordStart, "a block of " + length + " bytes for series '" + one.name
                    + "' is too short to hold " + steps + " values");
            }
            one.length += (int) steps;
            one.endSeconds = end;
            one.blocks.add(new Block(blockOffset, (int) length, blockCrc, codecId, (int) steps));
            blockOffset += length;
        }
        walk.skip(blockOffset - walk.offset);
    }

    /** Reads the values of the series numbered {@code index}. */
    public double[] readValues(int index) throws IOException {
        try (RandomAccessFile values = new RandomAccessFile(file, "r")) {
            return readValues(values, index);
        }
    }

    /** Reads the values of every series, in the order they are defined. */
    public List<double[]> readAllValues() throws IOException {
        List<double[]> all = new ArrayList<>(series.size());
        try (RandomAccessFile values = new RandomAccessFile(file, "r")) {
            for (int index = 0; index < series.size(); index++) {
                all.add(readValues(values, index));
            }
        }
        return all;
    }

    private double[] readValues(RandomAccessFile values, int index) throws IOException {
        Series one = series.get(index);
        // Each block is checked and decoded into its own array before the next, and the
        // series is put together at the end. Space for the whole series is never set aside
        // on the word of the block table alone, which a damaged file could inflate.
        List<double[]> parts = new ArrayList<>(one.blocks.size());
        for (Block block : one.blocks) {
            String where = "'" + file + "' at byte " + block.offset + ": series '" + one.name + "': ";
            // The file may have been replaced since it was opened; a block past its end is then stale.
            if (block.offset + block.length > values.length()) {
                throw new PixieFormatException(where + "the file ends inside a block; it has changed since it was opened");
            }
            byte[] bytes = new byte[block.length];
            values.seek(block.offset);
            values.readFully(bytes);
            if (PixieFormat.crc32(bytes, 0, bytes.length) != block.crc) {
                throw new PixieFormatException(where + "a block's checksum does not match");
            }
            PixieCodec codec = PixieCodec.byId(block.codecId).orElseThrow(() -> new PixieFormatException(
                where + "a block uses codec " + block.codecId + ", which is not known to this version of Kalix"));
            double[] part = new double[block.steps];
            try {
                codec.decode(bytes, block.steps, part, 0);
            } catch (IOException e) {
                // The codec says what is wrong with the block; add which block it is.
                throw new PixieFormatException(where + e.getMessage());
            }
            parts.add(part);
        }
        if (parts.size() == 1) {
            return parts.get(0);
        }
        double[] out = new double[one.length];
        int written = 0;
        for (double[] part : parts) {
            System.arraycopy(part, 0, out, written, part.length);
            written += part.length;
        }
        return out;
    }
}
