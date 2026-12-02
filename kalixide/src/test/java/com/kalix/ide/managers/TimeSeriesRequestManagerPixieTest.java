package com.kalix.ide.managers;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.pixie.PixieCodec;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.time.LocalDateTime;
import java.time.ZoneOffset;
import java.util.Base64;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * The pixie payload of a get_result reply: the series' values as one block of a Pixie
 * codec, base64-encoded, with the codec named in the reply and the start, timestep and
 * count in its metadata. Each test encodes a known series as the engine does and decodes it
 * with the IDE's decoder.
 */
class TimeSeriesRequestManagerPixieTest {

    private static final long HOUR = 3600L;
    /** The form the engine writes in a reply's metadata (u64_to_iso_datetime_string). */
    private static final String START_2020 = "2020-01-01T00:00:00.000Z";

    private static String payload(PixieCodec codec, double[] values) {
        return Base64.getEncoder().encodeToString(codec.encode(values, 0, values.length));
    }

    private static TimeSeriesData decode(PixieCodec codec, double[] values, String start, long step)
            throws IOException {
        return TimeSeriesRequestManager.decodePixiePayload("test.series", payload(codec, values),
            codec.codecName(), start, step, values.length);
    }

    @Test
    void everyCodecReturnsEachValueBitForBit() throws Exception {
        double[] expected = {1.0, 2.5, 3.14159, -7.0, 0.0, -0.0, 1e-9, 1e9, Double.NaN,
            Double.longBitsToDouble(0x7ff80000deadbeefL), Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 4.0, 4.0};
        for (PixieCodec codec : PixieCodec.values()) {
            double[] decoded = decode(codec, expected, START_2020, HOUR).getValues();
            assertEquals(expected.length, decoded.length);
            for (int i = 0; i < expected.length; i++) {
                assertEquals(Double.doubleToRawLongBits(expected[i]), Double.doubleToRawLongBits(decoded[i]),
                    codec.codecName() + " value " + i);
            }
        }
    }

    @Test
    void timestampsComeFromTheStartAndTheTimestep() throws Exception {
        double[] values = {10.0, 11.0, 12.0, 13.0, 14.0};
        TimeSeriesData decoded = decode(PixieCodec.DEFAULT, values, START_2020, HOUR);
        long start = LocalDateTime.of(2020, 1, 1, 0, 0).toInstant(ZoneOffset.UTC).toEpochMilli();
        for (int i = 0; i < values.length; i++) {
            assertEquals(start + i * HOUR * 1000, decoded.getTimestamps()[i], "timestamp " + i);
        }
        assertTrue(decoded.isContiguous());
    }

    @Test
    void aStartBefore1970IsKept() throws Exception {
        TimeSeriesData decoded = decode(PixieCodec.PX1, new double[] {1.0, 2.0, 3.0},
            "1889-01-01T00:00:00.000Z", 86_400L);
        long start = LocalDateTime.of(1889, 1, 1, 0, 0).toInstant(ZoneOffset.UTC).toEpochMilli();
        assertTrue(start < 0);
        assertEquals(start, decoded.getTimestamps()[0]);
        assertEquals(start + 2 * 86_400_000L, decoded.getTimestamps()[2]);
    }

    @Test
    void aLargeSeriesIsLossless() throws Exception {
        double[] values = new double[200_000];
        for (int i = 0; i < values.length; i++) {
            values[i] = i % 7 == 0 ? 0.0 : 100.0 + Math.sin(i * 0.01) * 50.0;
        }
        for (PixieCodec codec : PixieCodec.values()) {
            double[] decoded = decode(codec, values, START_2020, HOUR).getValues();
            assertTrue(java.util.Arrays.equals(values, decoded), codec.codecName());
        }
    }

    @Test
    void anEmptySeriesHasAnEmptyPayload() throws Exception {
        TimeSeriesData decoded = TimeSeriesRequestManager.decodePixiePayload(
            "empty.series", "", PixieCodec.DEFAULT.codecName(), START_2020, HOUR, 0);
        assertEquals(0, decoded.getPointCount());
    }

    @Test
    void anUnknownCodecIsRefusedByName() {
        IOException e = assertThrows(IOException.class, () -> TimeSeriesRequestManager.decodePixiePayload(
            "node.a.dsflow", "AAAA", "gorilla_double", START_2020, HOUR, 3));
        assertTrue(e.getMessage().contains("gorilla_double") && e.getMessage().contains("node.a.dsflow"),
            e.getMessage());
    }

    @Test
    void aCountThatDoesNotMatchThePayloadIsRefused() {
        String three = payload(PixieCodec.RAW, new double[] {1.0, 2.0, 3.0});
        assertThrows(IOException.class, () -> TimeSeriesRequestManager.decodePixiePayload(
            "s", three, "raw", START_2020, HOUR, 4));
    }
}
