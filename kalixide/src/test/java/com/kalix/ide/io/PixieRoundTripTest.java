package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * The IDE's series through a Pixie file and back: what {@link PixieWriter} puts on the
 * file's regular grid, and what {@link PixieReader} hands back. The format itself is
 * covered by {@code io.pixie.PixieFixtureTest}.
 */
class PixieRoundTripTest {

    @TempDir
    Path tempDir;

    private String path(String name) {
        return tempDir.resolve(name + ".pxy").toString();
    }

    private static TimeSeriesData daily(LocalDateTime start, int count, double first) {
        LocalDateTime[] times = new LocalDateTime[count];
        double[] values = new double[count];
        for (int i = 0; i < count; i++) {
            times[i] = start.plusDays(i);
            values[i] = first + i;
        }
        return new TimeSeriesData(times, values);
    }

    private static final LocalDateTime Y2020 = LocalDateTime.of(2020, 1, 1, 0, 0);

    @Test
    void reloadedSeriesNestsByDottedName() throws Exception {
        new PixieWriter().writeToFile(path("run_out"), List.of(new NamedSeries("node.x.dsflow", daily(Y2020, 2, 1.0))));

        List<NamedSeries> read = PixieReader.readAllSeries(path("run_out"));
        assertEquals(1, read.size());
        // Name stays whole for the legend; path nests like the in-memory run (matching CSV).
        assertEquals("node.x.dsflow", read.get(0).name());
        assertEquals(List.of("node", "x", "dsflow"), read.get(0).path());
    }

    /**
     * Timestamps and values round-trip. A Pixie file holds epoch SECONDS while
     * TimeSeriesData holds epoch MILLISECONDS; the two meet in the writer and the reader.
     */
    @Test
    void timestampsAndValuesRoundTripExactly() throws Exception {
        LocalDateTime[] times = new LocalDateTime[365];
        double[] values = new double[365];
        for (int i = 0; i < times.length; i++) {
            times[i] = Y2020.plusDays(i);
            values[i] = i % 30 == 3 ? Double.NaN : 100.0 + 10.0 * Math.sin(i * 0.1);
        }
        TimeSeriesData data = new TimeSeriesData(times, values);
        new PixieWriter().writeToFile(path("daily"), List.of(new NamedSeries("flow", data)));

        TimeSeriesData read = PixieReader.readSeries(path("daily"), "flow");
        assertArrayEquals(data.getTimestamps(), read.getTimestamps());
        assertArrayEquals(values, read.getValues(), 0.0);

        PixieReader.SeriesInfo info = PixieReader.getSeriesInfo(path("daily")).get(0);
        assertEquals(86_400, info.timestepSeconds());
        assertEquals(365, info.pointCount());
        assertEquals(Y2020, info.startTime());
        assertEquals(Y2020.plusDays(364), info.endTime());
    }

    @Test
    void timestampsBefore1970RoundTripExactly() throws Exception {
        TimeSeriesData data = daily(LocalDateTime.of(1889, 1, 1, 0, 0), 30, 5.0);
        assertTrue(data.getFirstTimestamp() < 0);
        new PixieWriter().writeToFile(path("old"), List.of(new NamedSeries("flow", data)));

        TimeSeriesData read = PixieReader.readSeries(path("old"), "flow");
        assertArrayEquals(data.getTimestamps(), read.getTimestamps());
        assertArrayEquals(data.getValues(), read.getValues(), 0.0);
    }

    /** A file holds a regular grid, so a series whose missing points were dropped goes back on it. */
    @Test
    void aSeriesWithDroppedPointsIsWrittenOnItsGridWithNaNInTheGaps() throws Exception {
        LocalDateTime[] times = new LocalDateTime[19];
        double[] values = new double[19];
        for (int i = 0, day = 0; i < times.length; i++, day++) {
            if (day == 7) {
                day++; // the eighth day is missing
            }
            times[i] = Y2020.plusDays(day);
            values[i] = day;
        }
        TimeSeriesData gappy = new TimeSeriesData(times, values);
        new PixieWriter().writeToFile(path("gappy"), List.of(new NamedSeries("flow", gappy)));

        TimeSeriesData read = PixieReader.readSeries(path("gappy"), "flow");
        assertEquals(20, read.getPointCount());
        assertTrue(Double.isNaN(read.getValues()[7]));
        assertEquals(6.0, read.getValues()[6]);
        assertEquals(8.0, read.getValues()[8]);
        assertEquals(19.0, read.getValues()[19]);
    }

    /** Filling gaps changes no value: an infinity stays an infinity. */
    @Test
    void infiniteValuesSurviveInASeriesWithGaps() throws Exception {
        LocalDateTime[] times = new LocalDateTime[19];
        double[] values = new double[19];
        for (int i = 0, day = 0; i < times.length; i++, day++) {
            if (day == 7) {
                day++;
            }
            times[i] = Y2020.plusDays(day);
            values[i] = day;
        }
        values[2] = Double.POSITIVE_INFINITY;
        values[12] = Double.NEGATIVE_INFINITY;
        new PixieWriter().writeToFile(path("inf"), List.of(new NamedSeries("flow", new TimeSeriesData(times, values))));

        double[] read = PixieReader.readSeries(path("inf"), "flow").getValues();
        assertEquals(20, read.length);
        assertEquals(Double.POSITIVE_INFINITY, read[2]);
        assertEquals(Double.NEGATIVE_INFINITY, read[13], "the point after the gap sits one slot later");
        assertTrue(Double.isNaN(read[7]));
    }

    /** A point that is off the grid is refused, and is not moved onto it. */
    @Test
    void aPointOffTheGridIsRefusedWhetherOrNotTheSeriesHasGaps() {
        LocalDateTime[] times = new LocalDateTime[19];
        double[] values = new double[19];
        for (int i = 0, day = 0; i < times.length; i++, day++) {
            if (day == 7) {
                day++;
            }
            times[i] = Y2020.plusDays(day);
            values[i] = day;
        }
        times[12] = times[12].plusMinutes(10);
        TimeSeriesData jittered = new TimeSeriesData(times, values);
        IOException e = assertThrows(IOException.class,
            () -> new PixieWriter().writeToFile(path("jitter"), List.of(new NamedSeries("gauge", jittered))));
        assertTrue(e.getMessage().contains("'gauge'") && e.getMessage().contains("not on"), e.getMessage());
    }

    @Test
    void aSeriesWhoseGapsWouldFillTooManyValuesIsRefused() {
        // Twenty daily points, then twenty more a million years on.
        long day = 86_400_000L;
        long[] times = new long[40];
        double[] values = new double[40];
        for (int i = 0; i < 40; i++) {
            times[i] = (i < 20 ? i : 365_250_000L + i) * day;
            values[i] = i;
        }
        TimeSeriesData sparse = new TimeSeriesData(times, values);
        IOException e = assertThrows(IOException.class,
            () -> new PixieWriter().writeToFile(path("sparse"), List.of(new NamedSeries("s", sparse))));
        assertTrue(e.getMessage().contains("too many"), e.getMessage());
    }

    @Test
    void aSeriesWithNoRegularStepIsRefusedByName() {
        LocalDateTime[] times = {Y2020, Y2020.plusMinutes(13), Y2020.plusHours(7), Y2020.plusHours(7).plusSeconds(90),
            Y2020.plusDays(3), Y2020.plusDays(3).plusMinutes(1)};
        TimeSeriesData irregular = new TimeSeriesData(times, new double[] {1, 2, 3, 4, 5, 6});
        IOException e = assertThrows(IOException.class,
            () -> new PixieWriter().writeToFile(path("irregular"), List.of(new NamedSeries("gauge", irregular))));
        assertTrue(e.getMessage().contains("'gauge'") && e.getMessage().contains("regular step"), e.getMessage());
    }

    @Test
    void aStartThatIsNotAWholeSecondIsRefused() {
        long start = 1_577_836_800_500L; // half a second into 2020
        TimeSeriesData offset = new TimeSeriesData(new long[] {start, start + 1000, start + 2000}, new double[] {1, 2, 3});
        IOException e = assertThrows(IOException.class,
            () -> new PixieWriter().writeToFile(path("offset"), List.of(new NamedSeries("s", offset))));
        assertTrue(e.getMessage().contains("whole second"), e.getMessage());
    }

    /**
     * The file has one step, the smallest that any series shows. A series with fewer points
     * is put on that grid, with NaN where it has none.
     */
    @Test
    void sparserSeriesAreWrittenOnTheFilesStepWithNaNInTheirGaps() throws Exception {
        // Beside a full daily series: one that holds only days 3 and 8, and one that holds
        // every second day.
        TimeSeriesData two = new TimeSeriesData(
            new LocalDateTime[] {Y2020.plusDays(3), Y2020.plusDays(8)}, new double[] {30, 80});
        LocalDateTime[] alternate = new LocalDateTime[6];
        double[] alternateValues = new double[6];
        for (int i = 0; i < 6; i++) {
            alternate[i] = Y2020.plusDays(2L * i);
            alternateValues[i] = 2 * i;
        }
        new PixieWriter().writeToFile(path("sparser"), List.of(
            new NamedSeries("daily", daily(Y2020, 30, 1.0)),
            new NamedSeries("two", two),
            new NamedSeries("alternate", new TimeSeriesData(alternate, alternateValues))));

        List<NamedSeries> read = PixieReader.readAllSeries(path("sparser"));
        assertEquals(86_400, PixieReader.getSeriesInfo(path("sparser")).get(0).timestepSeconds());
        assertEquals(30, read.get(0).data().getPointCount());
        double[] twoRead = read.get(1).data().getValues();
        assertEquals(6, twoRead.length);
        assertEquals(30.0, twoRead[0]);
        assertEquals(80.0, twoRead[5]);
        assertTrue(Double.isNaN(twoRead[1]) && Double.isNaN(twoRead[4]));
        assertEquals(Y2020.plusDays(3), PixieReader.getSeriesInfo(path("sparser")).get(1).startTime());
        double[] alternateRead = read.get(2).data().getValues();
        assertEquals(11, alternateRead.length);
        for (int day = 0; day <= 10; day++) {
            if (day % 2 == 0) {
                assertEquals(day, alternateRead[day]);
            } else {
                assertTrue(Double.isNaN(alternateRead[day]), "day " + day);
            }
        }
    }

    @Test
    void aSeriesThatIsNotOnTheFilesStepIsRefused() {
        // Every second day and every third day: the third-day points are off a two-day grid.
        LocalDateTime[] seconds = {Y2020, Y2020.plusDays(2), Y2020.plusDays(4), Y2020.plusDays(6)};
        LocalDateTime[] thirds = {Y2020, Y2020.plusDays(3), Y2020.plusDays(6)};
        IOException e = assertThrows(IOException.class, () -> new PixieWriter().writeToFile(path("steps"), List.of(
            new NamedSeries("seconds", new TimeSeriesData(seconds, new double[] {1, 2, 3, 4})),
            new NamedSeries("thirds", new TimeSeriesData(thirds, new double[] {1, 2, 3})))));
        assertTrue(e.getMessage().contains("'thirds'") && e.getMessage().contains("step of 172800s"), e.getMessage());
    }

    /** One point gives no timestep. The file records 0, as the engine's writer does. */
    @Test
    void aFileOfOnePointSeriesRecordsNoTimestep() throws Exception {
        new PixieWriter().writeToFile(path("one"), List.of(new NamedSeries("s", daily(Y2020, 1, 1.5))));

        PixieReader.SeriesInfo info = PixieReader.getSeriesInfo(path("one")).get(0);
        assertEquals(0, info.timestepSeconds());
        assertEquals(1, info.pointCount());
        assertEquals(1.5, PixieReader.readSeries(path("one"), "s").getValues()[0]);
    }

    @Test
    void seriesOfDifferentExtentsAndAnEmptyOneShareAFile() throws Exception {
        TimeSeriesData empty = new TimeSeriesData(new LocalDateTime[0], new double[0]);
        TimeSeriesData late = daily(Y2020.plusDays(10), 5, 50.0);
        new PixieWriter().writeToFile(path("mixed"), List.of(
            new NamedSeries("full", daily(Y2020, 30, 1.0)),
            new NamedSeries("empty", empty),
            new NamedSeries("late", late),
            new NamedSeries("one", daily(Y2020.plusDays(2), 1, 9.0))));

        List<NamedSeries> read = PixieReader.readAllSeries(path("mixed"));
        assertEquals(List.of("full", "empty", "late", "one"), read.stream().map(NamedSeries::name).toList());
        assertEquals(30, read.get(0).data().getPointCount());
        assertEquals(0, read.get(1).data().getPointCount());
        assertArrayEquals(late.getTimestamps(), read.get(2).data().getTimestamps());
        assertArrayEquals(late.getValues(), read.get(2).data().getValues(), 0.0);
        assertEquals(9.0, read.get(3).data().getValues()[0]);

        List<PixieReader.SeriesInfo> infos = PixieReader.getSeriesInfo(path("mixed"));
        assertNull(infos.get(1).startTime(), "an empty series has no start");
        assertEquals(Y2020.plusDays(10), infos.get(2).startTime());
        assertEquals(86_400, infos.get(3).timestepSeconds(), "a one-point series takes the file's step");
    }

    @Test
    void aSeriesThatIsNotInTheFileIsReported() throws Exception {
        new PixieWriter().writeToFile(path("named"), List.of(new NamedSeries("a", daily(Y2020, 3, 1.0))));
        IOException e = assertThrows(IOException.class, () -> PixieReader.readSeries(path("named"), "b"));
        assertTrue(e.getMessage().contains("b"), e.getMessage());
    }
}
