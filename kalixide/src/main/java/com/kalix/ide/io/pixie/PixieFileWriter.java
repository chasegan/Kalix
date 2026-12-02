package com.kalix.ide.io.pixie;

import java.io.IOException;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Writes one Pixie file ({@code .pxy}): the header on creation, then {@code define} and
 * {@code chunk} records as they are given, then the end record on {@link #finish}.
 *
 * <p>The format is {@code docs/pixie-format.md}; the engine's writer is
 * {@code src/io/pixie/writer.rs}, and the two produce the same bytes for the same calls.
 * The caller owns the stream and closes it.
 */
public final class PixieFileWriter {

    private final OutputStream out;
    private final long stepSeconds;
    /** For each defined series, the timestamp its next chunk must start at; null while the series is empty. */
    private final List<Long> nextStart = new ArrayList<>();

    /**
     * Starts a file for series on {@code stepSeconds}. A step size of 0 means the step is
     * unknown, and each series may then hold one value at most.
     */
    public PixieFileWriter(OutputStream out, long stepSeconds) throws IOException {
        if (stepSeconds < 0) {
            throw new IllegalArgumentException("step size " + stepSeconds + " is negative");
        }
        this.out = out;
        this.stepSeconds = stepSeconds;
        ByteBuffer header = littleEndian(PixieFormat.HEADER_LENGTH);
        header.put(PixieFormat.MAGIC).putShort((short) PixieFormat.VERSION).putLong(stepSeconds);
        header.putInt(PixieFormat.crc32(header.array(), 0, 16));
        out.write(header.array());
    }

    private static ByteBuffer littleEndian(int capacity) {
        return ByteBuffer.allocate(capacity).order(ByteOrder.LITTLE_ENDIAN);
    }

    /** Adds a series and returns its number. */
    public int define(String name) throws IOException {
        byte[] encoded = name.getBytes(StandardCharsets.UTF_8);
        ByteBuffer record = littleEndian(5 + encoded.length + 4);
        record.put((byte) PixieFormat.TAG_DEFINE).putInt(encoded.length).put(encoded);
        record.putInt(PixieFormat.crc32(record.array(), 0, 5 + encoded.length));
        out.write(record.array());
        nextStart.add(null);
        return nextStart.size() - 1;
    }

    /**
     * Writes one chunk: the steps {@code [from, to)} of each array in {@code values}, starting
     * at {@code startSeconds}, for the series numbered in {@code seriesNumbers}.
     *
     * <p>The series numbers are in increasing order, and each series continues from where its
     * previous chunk ended.
     */
    public void writeChunk(long startSeconds, int[] seriesNumbers, double[][] values, int from, int to,
                           PixieCodec codec) throws IOException {
        int steps = to - from;
        if (seriesNumbers.length == 0 || seriesNumbers.length != values.length) {
            throw new IllegalArgumentException("a chunk needs one array of values per series, and at least one");
        }
        if (steps < 1 || steps > PixieFormat.MAX_CHUNK_STEPS) {
            throw new IllegalArgumentException(steps + " steps is outside 1 to " + PixieFormat.MAX_CHUNK_STEPS);
        }
        if (stepSeconds == 0 && steps != 1) {
            throw new IllegalArgumentException(steps + " steps with an unknown step size");
        }
        long end = Math.addExact(startSeconds, Math.multiplyExact(stepSeconds, steps));
        for (int i = 0; i < seriesNumbers.length; i++) {
            int number = seriesNumbers[i];
            if (i > 0 && number <= seriesNumbers[i - 1]) {
                throw new IllegalArgumentException("series " + number + " is out of order");
            }
            if (number < 0 || number >= nextStart.size()) {
                throw new IllegalArgumentException("series " + number + " is not defined");
            }
            Long expected = nextStart.get(number);
            if (expected != null && stepSeconds == 0) {
                throw new IllegalArgumentException(
                    "series " + number + " already has a value, and the step size is unknown");
            }
            if (expected != null && expected != startSeconds) {
                throw new IllegalArgumentException(
                    "series " + number + " continues at " + expected + ", not at " + startSeconds);
            }
        }

        // The header and block table need each block's length and checksum, so the
        // blocks are encoded before anything is written.
        byte[][] blocks = new byte[seriesNumbers.length][];
        int fixedAndTable = PixieFormat.CHUNK_FIXED_LENGTH + seriesNumbers.length * PixieFormat.TABLE_ENTRY_LENGTH;
        ByteBuffer record = littleEndian(fixedAndTable + 4);
        record.put((byte) PixieFormat.TAG_CHUNK).putLong(startSeconds).putInt(steps).putInt(seriesNumbers.length);
        for (int i = 0; i < seriesNumbers.length; i++) {
            blocks[i] = codec.encode(values[i], from, to);
            record.putInt(seriesNumbers[i]).put((byte) codec.id()).putInt(blocks[i].length);
            record.putInt(PixieFormat.crc32(blocks[i], 0, blocks[i].length));
        }
        record.putInt(PixieFormat.crc32(record.array(), 0, fixedAndTable));
        out.write(record.array());
        for (byte[] block : blocks) {
            out.write(block);
        }
        for (int number : seriesNumbers) {
            nextStart.set(number, end);
        }
    }

    /**
     * One whole series to write: its name, the time of its first value in seconds since
     * 1970-01-01T00:00:00Z, and its first {@code length} values. The start of an empty series
     * is not used.
     */
    public record Series(String name, long startSeconds, double[] values, int length) {
    }

    /**
     * The uncompressed size {@link #writeAll} aims to keep a chunk under, so that writing a
     * large file does not hold all of its blocks in memory at once, and the fewest steps it
     * will cut a chunk to. The engine's {@code write_file} uses the same figures.
     */
    private static final long TARGET_CHUNK_BYTES = 128L << 20;
    private static final int MIN_CHUNK_STEPS = 4096;

    /**
     * Writes whole series as one complete file. Series that share a start and a length are
     * written side by side in the same chunks, as the engine's {@code write_file} does.
     */
    public static void writeAll(OutputStream out, long stepSeconds, List<Series> series, PixieCodec codec)
            throws IOException {
        writeAll(out, stepSeconds, series, codec, TARGET_CHUNK_BYTES);
    }

    /** {@link #writeAll}, with the chunk size target given so tests can ask for small chunks. */
    static void writeAll(OutputStream out, long stepSeconds, List<Series> series, PixieCodec codec,
                         long targetChunkBytes) throws IOException {
        PixieFileWriter writer = new PixieFileWriter(out, stepSeconds);
        for (Series one : series) {
            writer.define(one.name);
        }
        // Groups are written in the order their first series appears.
        boolean[] written = new boolean[series.size()];
        for (int first = 0; first < series.size(); first++) {
            Series lead = series.get(first);
            if (written[first] || lead.length == 0) {
                continue;
            }
            List<Integer> group = new ArrayList<>();
            for (int i = first; i < series.size(); i++) {
                Series other = series.get(i);
                if (other.startSeconds == lead.startSeconds && other.length == lead.length) {
                    group.add(i);
                    written[i] = true;
                }
            }
            int[] numbers = group.stream().mapToInt(Integer::intValue).toArray();
            double[][] values = group.stream().map(i -> series.get(i).values).toArray(double[][]::new);
            int chunkSteps = (int) Math.max(MIN_CHUNK_STEPS,
                Math.min(PixieFormat.MAX_CHUNK_STEPS, targetChunkBytes / (8L * numbers.length)));
            for (int from = 0; from < lead.length; from += chunkSteps) {
                int to = Math.min(lead.length, from + chunkSteps);
                writer.writeChunk(lead.startSeconds + from * stepSeconds, numbers, values, from, to, codec);
            }
        }
        writer.finish();
    }

    /** Writes the end record and flushes. A file is complete only after this. */
    public void finish() throws IOException {
        ByteBuffer record = littleEndian(9);
        record.put((byte) PixieFormat.TAG_END).putInt(nextStart.size());
        record.putInt(PixieFormat.crc32(record.array(), 0, 5));
        out.write(record.array());
        out.flush();
    }
}
