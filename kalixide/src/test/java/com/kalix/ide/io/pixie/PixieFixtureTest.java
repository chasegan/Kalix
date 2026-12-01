package com.kalix.ide.io.pixie;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.util.List;
import java.util.OptionalLong;

import org.junit.jupiter.api.Test;

/**
 * Holds the IDE's Pixie reader and writer to the fixture file the engine commits and pins
 * ({@code the_writer_reproduces_the_fixture_shared_with_the_ide} in
 * {@code src/io/pixie/tests.rs}). A change to the format or to an encoder on either side
 * fails one of the two suites.
 */
class PixieFixtureTest {

    private static final File FIXTURE = new File("../src/tests/example_data/pixie/shared_fixture.pxy");

    private static final long DAY = 86_400;
    private static final long START_1890 = -2_524_521_600L;
    private static final long START_2020 = 1_577_836_800L;
    private static final int LEN = 3000;

    // The values of the fixture, by the same integer arithmetic the engine's test uses.

    private static double[] flow() {
        double[] values = new double[LEN];
        for (int i = 0; i < LEN; i++) {
            values[i] = i % 5 == 0 ? 0.0 : (i % 97) * 0.37 + (i / 97) * 1e-3;
        }
        return values;
    }

    private static double[] level() {
        double[] values = new double[LEN];
        for (int i = 0; i < LEN; i++) {
            values[i] = i % 211 == 7 ? Double.NaN : 80_000.0 + ((i * 7919) % 1000) * 1e-7;
        }
        return values;
    }

    /** Unrelated bit patterns, from a xorshift generator. */
    private static double[] late() {
        double[] values = new double[LEN - 1000];
        long state = 0x9e3779b97f4a7c15L;
        for (int i = 0; i < values.length; i++) {
            state ^= state << 13;
            state ^= state >>> 7;
            state ^= state << 17;
            values[i] = Double.longBitsToDouble(state);
        }
        return values;
    }

    private static void assertSameBits(double[] expected, double[] actual, String what) {
        assertEquals(expected.length, actual.length, what + ": length");
        for (int i = 0; i < expected.length; i++) {
            assertEquals(Double.doubleToRawLongBits(expected[i]), Double.doubleToRawLongBits(actual[i]),
                what + ": value " + i);
        }
    }

    @Test
    void theFixtureReadsBackAsTheValuesItWasBuiltFrom() throws IOException {
        PixieFile file = PixieFile.open(FIXTURE);
        assertEquals(DAY, file.stepSeconds());
        List<PixieFile.Series> series = file.series();
        assertEquals(List.of("node.gauge.flow", "node.dam.level", "never written", "late, with ünïcode",
            "flow again, px1", "level again, lz4s"), series.stream().map(PixieFile.Series::name).toList());

        assertEquals(OptionalLong.of(START_1890), series.get(0).startSeconds());
        assertEquals(OptionalLong.empty(), series.get(2).startSeconds());
        assertEquals(OptionalLong.of(START_1890 + 1000 * DAY), series.get(3).startSeconds());
        assertEquals(OptionalLong.of(START_2020), series.get(4).startSeconds());
        assertEquals(List.of(2, 1, 0), List.copyOf(series.get(0).codecIds()));

        assertSameBits(flow(), file.readValues(0), "flow");
        assertSameBits(level(), file.readValues(1), "level");
        assertEquals(0, file.readValues(2).length);
        assertSameBits(late(), file.readValues(3), "late");
        assertSameBits(flow(), file.readValues(4), "flow again");
        assertSameBits(level(), file.readValues(5), "level again");

        List<double[]> all = file.readAllValues();
        assertEquals(6, all.size());
        assertSameBits(late(), all.get(3), "late, read with the rest");
    }

    @Test
    void theWriterReproducesTheFixtureByteForByte() throws IOException {
        double[] flow = flow();
        double[] level = level();
        double[] late = late();
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        PixieFileWriter writer = new PixieFileWriter(bytes, DAY);
        writer.define("node.gauge.flow");
        writer.define("node.dam.level");
        writer.define("never written");
        int[] cuts = {0, 1000, 1001, LEN};
        PixieCodec[] codecs = {PixieCodec.LZ4S, PixieCodec.PX1, PixieCodec.RAW};
        for (int c = 0; c < 3; c++) {
            int from = cuts[c];
            int to = cuts[c + 1];
            long start = START_1890 + from * DAY;
            if (from == 1000) {
                writer.define("late, with ünïcode");
            }
            if (from < 1000) {
                writer.writeChunk(start, new int[] {0, 1}, new double[][] {flow, level}, from, to, codecs[c]);
            } else {
                // The late series starts at step 1000, so its array is the others' shifted.
                double[] shifted = new double[LEN];
                System.arraycopy(late, 0, shifted, 1000, late.length);
                writer.writeChunk(start, new int[] {0, 1, 3}, new double[][] {flow, level, shifted}, from, to, codecs[c]);
            }
        }
        writer.define("flow again, px1");
        writer.define("level again, lz4s");
        writer.writeChunk(START_2020, new int[] {4}, new double[][] {flow}, 0, LEN, PixieCodec.PX1);
        writer.writeChunk(START_2020, new int[] {5}, new double[][] {level}, 0, LEN, PixieCodec.LZ4S);
        writer.finish();

        byte[] committed = Files.readAllBytes(FIXTURE.toPath());
        assertTrue(java.util.Arrays.equals(committed, bytes.toByteArray()),
            "the IDE's writer no longer produces the fixture shared with the engine");
    }

    /** Whole series cut into several chunks read back whole, as they do from one. */
    @Test
    void wholeSeriesWrittenInSeveralChunksReadBackWhole() throws IOException {
        double[] flow = flow();
        double[] level = level();
        double[] late = late();
        List<PixieFileWriter.Series> series = List.of(
            new PixieFileWriter.Series("flow", START_2020, flow, LEN),
            new PixieFileWriter.Series("level", START_2020, level, LEN),
            new PixieFileWriter.Series("empty", 0, new double[0], 0),
            new PixieFileWriter.Series("late", START_2020 + 1000 * DAY, late, late.length));
        // Room for two series of 4096 steps per chunk does not apply here: 4096 is the
        // fewest steps a chunk is cut to, so 3000 steps stay whole and a target of 1 byte
        // only shows that the minimum holds.
        ByteArrayOutputStream small = new ByteArrayOutputStream();
        PixieFileWriter.writeAll(small, DAY, series, PixieCodec.LZ4S, 1);
        File file = File.createTempFile("pixie-chunks", ".pxy");
        try {
            Files.write(file.toPath(), small.toByteArray());
            PixieFile read = PixieFile.open(file);
            assertEquals(1, read.series().get(0).blockCount(), "3000 steps are below the fewest a chunk is cut to");
            assertSameBits(flow, read.readValues(0), "flow");
            assertSameBits(level, read.readValues(1), "level");
            assertEquals(0, read.readValues(2).length);
            assertSameBits(late, read.readValues(3), "late");

            // A longer series is cut: 10,000 steps at 4096 a chunk is three chunks.
            double[] longSeries = new double[10_000];
            for (int i = 0; i < longSeries.length; i++) {
                longSeries[i] = i % 5 == 0 ? 0.0 : (i % 97) * 0.37;
            }
            ByteArrayOutputStream cut = new ByteArrayOutputStream();
            PixieFileWriter.writeAll(cut, DAY,
                List.of(new PixieFileWriter.Series("a", START_1890, longSeries, longSeries.length),
                    new PixieFileWriter.Series("b", START_1890, longSeries, longSeries.length)),
                PixieCodec.PX1, 2L * 8 * 4096);
            Files.write(file.toPath(), cut.toByteArray());
            PixieFile chunked = PixieFile.open(file);
            assertEquals(3, chunked.series().get(0).blockCount());
            assertSameBits(longSeries, chunked.readValues(1), "a series cut into three chunks");
        } finally {
            Files.delete(file.toPath());
        }
    }

    @Test
    void everyCodecRoundTripsEachLength() throws IOException {
        double[] values = level();
        values[3] = -0.0;
        values[4] = Double.longBitsToDouble(0x7ff80000deadbeefL);
        for (PixieCodec codec : PixieCodec.values()) {
            for (int length : new int[] {1, 2, 3, 13, 100, LEN}) {
                byte[] block = codec.encode(values, 0, length);
                double[] back = new double[length + 1];
                codec.decode(block, length, back, 1);
                double[] expected = java.util.Arrays.copyOf(values, length);
                assertSameBits(expected, java.util.Arrays.copyOfRange(back, 1, length + 1),
                    codec.codecName() + " at length " + length);
            }
            assertEquals(codec, PixieCodec.byId(codec.id()).orElseThrow());
            assertEquals(codec, PixieCodec.byName(codec.codecName()).orElseThrow());
        }
        assertTrue(PixieCodec.byId(3).isEmpty());
        assertArrayEquals(new byte[] {0, 0, 0, 0, 0, 0, (byte) 0xF8, 0x3F}, PixieCodec.RAW.encode(new double[] {1.5}, 0, 1));
    }
}
