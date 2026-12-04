package com.kalix.ide.io.pixie;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.TreeMap;
import java.util.zip.CRC32;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * What the IDE's Pixie reader refuses. Each file here is built by hand from the layout in
 * {@code docs/pixie-format.md}, so the reader is checked against the page and not against
 * the IDE's own writer. The engine's {@code src/io/pixie/tests.rs} holds its reader to the
 * same cases.
 */
class PixieFileRefusalTest {

    private static final long DAY = 86_400;

    @TempDir
    Path dir;

    // ----- Building a file by hand -----

    private static byte[] withCrc(byte[] bytes) {
        CRC32 crc = new CRC32();
        crc.update(bytes);
        return ByteBuffer.allocate(bytes.length + 4).order(ByteOrder.LITTLE_ENDIAN)
            .put(bytes).putInt((int) crc.getValue()).array();
    }

    private static int crcOf(byte[] bytes) {
        CRC32 crc = new CRC32();
        crc.update(bytes);
        return (int) crc.getValue();
    }

    private static byte[] header(long step, int version) {
        return withCrc(ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN)
            .put(new byte[] {'P', 'I', 'X', 'I', 'E', 0}).putShort((short) version).putLong(step).array());
    }

    private static byte[] define(byte[] name) {
        return withCrc(ByteBuffer.allocate(5 + name.length).order(ByteOrder.LITTLE_ENDIAN)
            .put((byte) 1).putInt(name.length).put(name).array());
    }

    private static byte[] define(String name) {
        return define(name.getBytes(StandardCharsets.UTF_8));
    }

    /** One block of a chunk: its series, its codec id and its bytes. */
    private record Block(int series, int codec, byte[] bytes) {
    }

    private static byte[] chunk(long start, int steps, Block... blocks) {
        ByteBuffer record = ByteBuffer.allocate(17 + 13 * blocks.length).order(ByteOrder.LITTLE_ENDIAN);
        record.put((byte) 2).putLong(start).putInt(steps).putInt(blocks.length);
        for (Block block : blocks) {
            record.putInt(block.series).put((byte) block.codec).putInt(block.bytes.length).putInt(crcOf(block.bytes));
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes(withCrc(record.array()));
        for (Block block : blocks) {
            out.writeBytes(block.bytes);
        }
        return out.toByteArray();
    }

    private static byte[] raw(double... values) {
        return PixieCodec.RAW.encode(values, 0, values.length);
    }

    private static byte[] join(byte[]... parts) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        for (byte[] part : parts) {
            out.writeBytes(part);
        }
        return out.toByteArray();
    }

    private File write(String name, byte[] bytes) throws IOException {
        Path path = dir.resolve(name);
        Files.write(path, bytes);
        return path.toFile();
    }

    /** Opens the file and reads every series. */
    private void readAll(String name, byte[] bytes) throws IOException {
        PixieFile.open(write(name, bytes)).readAllValues();
    }

    private String refusal(String name, byte[] bytes) {
        PixieFormatException e = assertThrows(PixieFormatException.class, () -> readAll(name, bytes), name);
        assertTrue(e.getMessage().contains(name), "the message names the file: " + e.getMessage());
        return e.getMessage();
    }

    private void assertRefused(String name, byte[] bytes, String expected) {
        String message = refusal(name, bytes);
        assertTrue(message.contains(expected), name + ": " + message);
    }

    /** A file of series a and b, with the given chunk records. */
    private static byte[] twoSeries(byte[]... chunks) {
        return join(header(DAY, 1), define("a"), define("b"), join(chunks));
    }

    // ----- A valid file, as the baseline -----

    @Test
    void aHandBuiltFileReads() throws IOException {
        byte[] bytes = join(header(DAY, 1), define("a"), define("b"),
            chunk(0, 2, new Block(0, 0, raw(1.0, 2.5)), new Block(1, 0, raw(-0.0, Double.POSITIVE_INFINITY))),
            chunk(2 * DAY, 1, new Block(0, 0, raw(3.0))),
            define("late"),
            chunk(3 * DAY, 1, new Block(2, 0, raw(9.0))));
        PixieFile file = PixieFile.open(write("valid.pxy", bytes));
        assertArrayEquals(new double[] {1.0, 2.5, 3.0}, file.readValues(0));
        assertEquals(2, file.readValues(1).length);
        assertArrayEquals(new double[] {9.0}, file.readValues(2));
        assertEquals(3 * DAY, file.series().get(2).startSeconds().getAsLong());
    }

    // ----- Files that are not Pixie -----

    @Test
    void filesThatAreNotPixieAreRefusedByWhatTheyAre() {
        assertRefused("empty.pxy", new byte[0], "too short");
        assertRefused("csv.pxy", "Date,flow\n2020-01-01,1.5\n2020-01-02,2.5\n".getBytes(StandardCharsets.UTF_8),
            "not a Pixie file");
        assertRefused("newer.pxy", header(DAY, 2), "version 2");
        assertRefused("tag.pxy", join(header(DAY, 1), new byte[] {9}), "unknown record tag 9");
        // A step the engine can hold and the IDE cannot.
        assertRefused("step.pxy", join(header(Long.MIN_VALUE, 1)), "step size is beyond");
        assertThrows(IOException.class, () -> PixieFile.open(dir.resolve("absent.pxy").toFile()));
    }

    @Test
    void bytesAfterTheLastRecordAreRefused() throws IOException {
        byte[] whole = join(header(DAY, 1), define("a"), chunk(0, 1, new Block(0, 0, raw(1.0))));
        readAll("whole.pxy", whole);
        // A zero byte is not a record tag, and neither is the 3 of the end record that an
        // unreleased version of the format wrote.
        assertRefused("trailing.pxy", join(whole, new byte[] {0}), "unknown record tag 0");
        assertRefused("old_end.pxy", join(whole, new byte[] {3}), "unknown record tag 3");
    }

    @Test
    void aSeriesNameThatIsNotUtf8IsRefused() {
        assertRefused("name.pxy", join(header(DAY, 1), define(new byte[] {(byte) 0xC3, 0x28})),
            "not valid UTF-8");
    }

    // ----- Chunk rules -----

    @Test
    void chunksThatBreakTheRulesAreRefused() {
        byte[] one = raw(1.0);
        assertRefused("undefined.pxy",
            twoSeries(chunk(0, 1, new Block(1, 0, one), new Block(2, 0, one))), "not defined");
        assertRefused("too_many.pxy",
            twoSeries(chunk(0, 1, new Block(0, 0, one), new Block(1, 0, one), new Block(2, 0, one))), "3 blocks");
        assertRefused("order.pxy",
            twoSeries(chunk(0, 1, new Block(1, 0, one), new Block(0, 0, one))), "out of order");
        assertRefused("twice.pxy",
            twoSeries(chunk(0, 1, new Block(0, 0, one), new Block(0, 0, one))), "out of order");
        assertRefused("gap.pxy",
            twoSeries(chunk(0, 1, new Block(0, 0, one)), chunk(2 * DAY, 1, new Block(0, 0, one))), "does not continue");
        assertRefused("overlap.pxy",
            twoSeries(chunk(0, 1, new Block(0, 0, one)), chunk(0, 1, new Block(0, 0, one))), "does not continue");
        assertRefused("no_steps.pxy", twoSeries(chunk(0, 0, new Block(0, 0, new byte[0]))), "0 steps");
        assertRefused("no_blocks.pxy", twoSeries(chunk(0, 1)), "0 blocks");
        assertRefused("too_many_steps.pxy",
            twoSeries(chunk(0, (1 << 24) + 1, new Block(0, 0, one))), "steps, outside 1 to");
        assertRefused("early.pxy",
            join(header(DAY, 1), chunk(0, 1, new Block(0, 0, one)), define("a")), "0 series defined");
    }

    @Test
    void anUnknownStepAllowsOneValuePerSeries() throws IOException {
        byte[] one = raw(1.0);
        readAll("one.pxy", join(header(0, 1), define("x"), chunk(0, 1, new Block(0, 0, one))));
        assertRefused("two_steps.pxy",
            join(header(0, 1), define("x"), chunk(0, 2, new Block(0, 0, raw(1.0, 2.0)))),
            "step size is unknown");
        assertRefused("two_chunks.pxy",
            join(header(0, 1), define("x"), chunk(0, 1, new Block(0, 0, one)), chunk(0, 1, new Block(0, 0, one))),
            "step size is unknown");
    }

    /** The engine holds the same limits, so the two readers accept and refuse the same files. */
    @Test
    void timesBeyondTheRangeOfATimestampAreRefused() {
        assertRefused("past_long.pxy",
            twoSeries(chunk(Long.MAX_VALUE - 5, 3, new Block(0, 0, raw(1.0, 2.0, 3.0)))),
            "beyond the range of a timestamp");
        // Step 2^62: two chunks of four steps that both start at 0 wrap to "continuous" in a long.
        byte[] four = raw(1.0, 2.0, 3.0, 4.0);
        assertRefused("wrap.pxy",
            join(header(1L << 62, 1), define("a"), chunk(0, 4, new Block(0, 0, four)), chunk(0, 4, new Block(0, 0, four))),
            "beyond the range of a timestamp");
        // Within a timestamp's range, but past what the IDE's millisecond series can hold.
        assertRefused("far.pxy",
            twoSeries(chunk(Long.MAX_VALUE / 500, 1, new Block(0, 0, raw(1.0)))), "beyond what the IDE can show");
    }

    // ----- Blocks -----

    @Test
    void aBlockTooShortForItsStepsIsRefusedWhenTheRecordsAreWalked() {
        assertRefused("short_raw.pxy", twoSeries(chunk(0, 2, new Block(0, 0, raw(1.0)))), "too short to hold 2 values");
        assertRefused("short_px1.pxy",
            twoSeries(chunk(0, 1 << 24, new Block(0, 1, new byte[0]))), "too short to hold 16777216 values");
        assertRefused("short_lz4s.pxy",
            twoSeries(chunk(0, 1 << 24, new Block(0, 2, new byte[100]))), "too short to hold 16777216 values");
    }

    @Test
    void aBlockThatDoesNotDecodeToItsStepsIsRefused() {
        assertRefused("long_raw.pxy", twoSeries(chunk(0, 2, new Block(0, 0, raw(1.0, 2.0, 3.0)))), "24 bytes where 16");
        byte[] px1 = PixieCodec.PX1.encode(new double[] {1.0, 2.0, 3.0}, 0, 3);
        assertRefused("px1_extra.pxy",
            twoSeries(chunk(0, 3, new Block(0, 1, join(px1, new byte[] {0})))), "px1 block");
        byte[] lz4s = PixieCodec.LZ4S.encode(new double[] {1.0, 2.0, 3.0}, 0, 3);
        assertRefused("lz4s_count.pxy", twoSeries(chunk(0, 4, new Block(0, 2, lz4s))), "lz4 block");
    }

    @Test
    void anUnknownCodecStopsOnlyTheSeriesThatUsesIt() throws IOException {
        byte[] bytes = join(header(DAY, 1), define("known"), define("future"),
            chunk(0, 2, new Block(0, 0, raw(1.0, 2.0)), new Block(1, 9, new byte[] {1, 2, 3})));
        PixieFile file = PixieFile.open(write("codec9.pxy", bytes));
        assertArrayEquals(new double[] {1.0, 2.0}, file.readValues(0));
        PixieFormatException e = assertThrows(PixieFormatException.class, () -> file.readValues(1));
        assertTrue(e.getMessage().contains("'future'") && e.getMessage().contains("codec 9"), e.getMessage());
    }

    /**
     * Many chunks of an unknown codec with empty blocks claim values at 34 bytes per 16
     * million. Reading must fail on the first block, not set aside space for the claim.
     */
    @Test
    void aFileThatClaimsFarMoreValuesThanItHoldsIsRefusedCheaply() throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        bytes.writeBytes(header(1, 1));
        bytes.writeBytes(define("bomb"));
        int steps = 1 << 24;
        for (long chunk = 0; chunk < 120; chunk++) {
            bytes.writeBytes(chunk(chunk * steps, steps, new Block(0, 9, new byte[0])));
        }
        PixieFile file = PixieFile.open(write("bomb.pxy", bytes.toByteArray()));
        assertEquals(120L * steps, file.series().get(0).length());
        PixieFormatException e = assertThrows(PixieFormatException.class, () -> file.readValues(0));
        assertTrue(e.getMessage().contains("codec 9"), e.getMessage());
    }

    // ----- Damage anywhere -----

    private static byte[] smallFile(PixieCodec codec) throws IOException {
        double[] a = new double[300];
        double[] b = new double[300];
        for (int i = 0; i < 300; i++) {
            a[i] = i % 5 == 0 ? 0.0 : 80_000.0 + i * 0.37;
            b[i] = i % 7;
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        PixieFileWriter writer = new PixieFileWriter(out, DAY);
        writer.define("a");
        writer.define("b");
        for (int from = 0; from < 300; from += 100) {
            writer.writeChunk(from * DAY, new int[] {0, 1}, new double[][] {a, b}, from, from + 100, codec);
        }
        writer.finish();
        return out.toByteArray();
    }

    /**
     * A file is valid after the header or any whole record. Cut anywhere else, it ends
     * inside a record: the whole records before it are read, and the bytes of the part
     * record are counted. Only a cut inside the header is refused.
     */
    @Test
    void aFileCutShortReadsAsItsWholeRecords() throws IOException {
        double[] a = new double[300];
        double[] b = new double[300];
        for (int i = 0; i < 300; i++) {
            a[i] = i % 5 == 0 ? 0.0 : 80_000.0 + i * 0.37;
            b[i] = i % 7;
        }
        // The file length after each record, with the series and steps it then holds.
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        TreeMap<Integer, int[]> whole = new TreeMap<>();
        bytes.writeBytes(header(DAY, 1));
        int headerLength = bytes.size();
        whole.put(bytes.size(), new int[] {0, 0});
        bytes.writeBytes(define("a"));
        whole.put(bytes.size(), new int[] {1, 0});
        bytes.writeBytes(define("b"));
        whole.put(bytes.size(), new int[] {2, 0});
        for (int from = 0; from < 300; from += 100) {
            bytes.writeBytes(chunk(from * DAY, 100,
                new Block(0, 0, PixieCodec.RAW.encode(a, from, from + 100)),
                new Block(1, 0, PixieCodec.RAW.encode(b, from, from + 100))));
            whole.put(bytes.size(), new int[] {2, from + 100});
        }
        byte[] all = bytes.toByteArray();

        for (int length = 0; length <= all.length; length++) {
            byte[] cut = Arrays.copyOf(all, length);
            int kept = length;
            if (length < headerLength) {
                assertThrows(PixieFormatException.class, () -> readAll("cut.pxy", cut),
                    () -> "accepted the first " + kept + " bytes, which is not a whole header");
                continue;
            }
            // The last whole record at or before the cut.
            Map.Entry<Integer, int[]> last = whole.floorEntry(length);
            int[] holds = last.getValue();
            PixieFile file = PixieFile.open(write("cut.pxy", cut));
            assertEquals(length - last.getKey(), file.incompleteBytes(), "part record after " + length + " bytes");
            assertEquals(holds[0], file.series().size(), "series after " + length + " bytes");
            double[][] full = {a, b};
            String[] names = {"a", "b"};
            for (int index = 0; index < holds[0]; index++) {
                PixieFile.Series one = file.series().get(index);
                assertEquals(names[index], one.name());
                // A chunk the file ends inside gives a series neither a start nor values.
                assertEquals(holds[1], one.length(), names[index] + " length after " + length + " bytes");
                assertEquals(holds[1] > 0, one.startSeconds().isPresent(),
                    names[index] + " start after " + length + " bytes");
                assertArrayEquals(Arrays.copyOf(full[index], holds[1]), file.readValues(index),
                    names[index] + " after " + length + " bytes");
            }
        }
    }

    /**
     * A changed byte is refused, with one exception. A change to a length can make a record
     * seem to run past the end of the file. The file then reads as the whole records before
     * it, with the rest counted as a part record. No change makes a value read differently.
     */
    @Test
    void aChangedByteIsRefusedOrReadsAsTheWholeRecordsBeforeIt() throws IOException {
        for (PixieCodec codec : PixieCodec.values()) {
            byte[] bytes = smallFile(codec);
            List<double[]> intact = PixieFile.open(write("intact.pxy", bytes)).readAllValues();
            int readShort = 0;
            for (int at = 0; at < bytes.length; at++) {
                byte[] damaged = bytes.clone();
                damaged[at] ^= 0x10;
                PixieFile file;
                List<double[]> read;
                try {
                    file = PixieFile.open(write("flip.pxy", damaged));
                    read = file.readAllValues();
                } catch (PixieFormatException refused) {
                    continue;
                }
                String where = codec.codecName() + ": byte " + at;
                assertTrue(file.incompleteBytes() > 0, where + " was accepted as a whole file");
                assertTrue(bytes.length - file.incompleteBytes() <= at, where + " is inside a record that was read");
                for (int index = 0; index < read.size(); index++) {
                    assertArrayEquals(Arrays.copyOf(intact.get(index), read.get(index).length), read.get(index), where);
                }
                readShort++;
            }
            // Lengths are a small part of the file.
            assertTrue(readShort * 20 < bytes.length, codec.codecName() + ": " + readShort + " changes read short");
        }
    }

    // ----- The decoders on bytes no encoder wrote -----

    @Test
    void lz4BlocksThatBreakTheFormatAreRefused() {
        // A zero offset, and an offset before the start of the output.
        assertThrows(IOException.class, () -> Lz4Block.decompress(new byte[] {0x10, 'a', 0, 0, 0}, 10));
        assertThrows(IOException.class, () -> Lz4Block.decompress(new byte[] {0x10, 'a', 5, 0, 0}, 10));
        // A literal length, and a match length, that run on for longer than the block or the output.
        byte[] longLiterals = new byte[200];
        Arrays.fill(longLiterals, (byte) 0xFF);
        assertThrows(IOException.class, () -> Lz4Block.decompress(longLiterals, 1 << 20));
        byte[] longMatch = new byte[200];
        Arrays.fill(longMatch, (byte) 0xFF);
        longMatch[0] = 0x1F;
        longMatch[1] = 'a';
        longMatch[2] = 1;
        longMatch[3] = 0;
        assertThrows(IOException.class, () -> Lz4Block.decompress(longMatch, 64));
    }

    @Test
    void lz4DecodesABlockItDidNotWrite() throws IOException {
        // Token 0x1F: 1 literal 'a', then offset 1 and a match of 15 + 4 + 21 = 40 that
        // overlaps its own output. Then the last sequence: 5 literals.
        byte[] block = {0x1F, 'a', 0x01, 0x00, 21, 0x50, 'a', 'a', 'a', 'a', 'a'};
        byte[] expected = new byte[46];
        Arrays.fill(expected, (byte) 'a');
        assertArrayEquals(expected, Lz4Block.decompress(block, 46));
    }

    @Test
    void px1BlocksThatBreakTheFormatAreRefused() {
        byte[] first = ByteBuffer.allocate(8).putLong(Double.doubleToRawLongBits(1.0)).array();
        // The bits `10`: a window used before one is set.
        assertThrows(IOException.class, () -> Px1Codec.decode(join(first, new byte[] {(byte) 0b1000_0000}), 2, new double[2], 0));
        // `11`, lead 31, width field 63: a window of 64 bits below 31 leading bits.
        byte[] wide = join(first, new byte[] {(byte) 0b1111_1111, (byte) 0b1111_1000}, new byte[8]);
        assertThrows(IOException.class, () -> Px1Codec.decode(wide, 2, new double[2], 0));
        // Cut short at every length.
        byte[] block = Px1Codec.encode(new double[] {1.0, 2.0, 3.0, 4.5, 4.5, 9.0}, 0, 6);
        for (int length = 0; length < block.length; length++) {
            byte[] cut = Arrays.copyOf(block, length);
            assertThrows(IOException.class, () -> Px1Codec.decode(cut, 6, new double[6], 0));
        }
    }

    /** Whatever the bytes, a decoder either returns or throws an IOException. */
    @Test
    void randomBlocksNeverThrowAnythingButAnIoException() {
        Random random = new Random(20261130);
        for (int i = 0; i < 20_000; i++) {
            byte[] block = new byte[1 + random.nextInt(96)];
            random.nextBytes(block);
            int count = 1 + random.nextInt(40);
            for (PixieCodec codec : PixieCodec.values()) {
                try {
                    codec.decode(block, count, new double[count], 0);
                } catch (IOException expected) {
                    // refused, which is fine
                }
            }
        }
    }
}
