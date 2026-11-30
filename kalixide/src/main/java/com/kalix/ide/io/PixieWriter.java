package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.pixie.PixieCodec;
import com.kalix.ide.io.pixie.PixieFileWriter;
import com.kalix.ide.utils.TimeFormatUtil;

import java.io.BufferedOutputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Writes the IDE's series to a Pixie file ({@code .pxy}). The format itself is written by
 * {@link PixieFileWriter}; this class puts {@link TimeSeriesData} into the shape the format
 * holds.
 *
 * <p>A Pixie file holds values on one regular step, in whole seconds, from a start for each
 * series. {@code TimeSeriesData} holds a timestamp per point and may have dropped its
 * missing points. A dropped point is written as NaN in its place on the grid. No value is
 * moved in time or changed: a series with a point that is not on its grid is refused, and so
 * is a file of series on different steps.
 */
public class PixieWriter {

    /**
     * The most values a series may hold once its gaps are filled. A series with two points a
     * long way apart would otherwise ask for a grid of any length.
     */
    private static final long MAX_GRID_VALUES = 1L << 28;

    /** One series ready to write: on its grid, with its start and step in seconds. */
    private record Gridded(String name, long startSeconds, long stepSeconds, double[] values, int length) {
    }

    /**
     * Writes {@code seriesList} to a new file at {@code path}, replacing any file there.
     *
     * @throws IOException if a series cannot be held by the format, or the file cannot be written
     */
    public void writeToFile(String path, List<NamedSeries> seriesList) throws IOException {
        if (seriesList == null || seriesList.isEmpty()) {
            throw new IllegalArgumentException("No series data to write");
        }
        List<Gridded> gridded = new ArrayList<>();
        for (NamedSeries named : seriesList) {
            gridded.add(onGrid(named));
        }
        // One step for the file. A series of one point or none has no step of its own (0)
        // and takes the others'.
        long step = gridded.stream().mapToLong(Gridded::stepSeconds).filter(s -> s > 0).findFirst().orElse(0);
        List<PixieFileWriter.Series> series = new ArrayList<>();
        for (Gridded one : gridded) {
            if (one.stepSeconds != 0 && one.stepSeconds != step) {
                throw new IOException("A Pixie file has one step size, but series '" + one.name
                    + "' has a step of " + one.stepSeconds + "s and another has a step of " + step + "s");
            }
            series.add(new PixieFileWriter.Series(one.name, one.startSeconds, one.values, one.length));
        }
        try (OutputStream out = new BufferedOutputStream(new FileOutputStream(path), 1 << 16)) {
            PixieFileWriter.writeAll(out, step, series, PixieCodec.DEFAULT);
        }
    }

    // The Pixie convention is epoch SECONDS (set by the Rust engine), while TimeSeriesData
    // holds epoch MILLISECONDS. This method is the single ms->s boundary for writing.
    private static Gridded onGrid(NamedSeries named) throws IOException {
        TimeSeriesData series = named.data();
        long[] timestamps = series.getTimestamps();
        double[] values = series.getValues();
        int length = series.getPointCount();
        if (length == 0) {
            return new Gridded(named.name(), 0, 0, new double[0], 0);
        }
        long first = timestamps[0];
        if (Math.floorMod(first, 1000L) != 0) {
            throw new IOException("Series '" + named.name()
                + "' does not start on a whole second, so it cannot be written as Pixie");
        }
        long startSeconds = Math.floorDiv(first, 1000L);
        if (length == 1) {
            return new Gridded(named.name(), startSeconds, 0, values, 1);
        }

        // Evenly spaced points are the grid already. Otherwise the series' cadence is the
        // grid, and the points it does not have are its gaps.
        long step = evenSpacing(timestamps, length);
        if (step < 0) {
            step = series.getNominalIntervalMillis();
        }
        if (step <= 0 || step % 1000L != 0) {
            throw new IOException("Series '" + named.name()
                + "' is not on a regular step of whole seconds, so it cannot be written as Pixie");
        }
        long slots = (timestamps[length - 1] - first) / step + 1;
        if (slots > MAX_GRID_VALUES) {
            throw new IOException("Series '" + named.name() + "' would hold " + slots
                + " values once its gaps are filled, which is too many to write as Pixie");
        }
        requireOnGrid(named.name(), timestamps, length, first, step);
        if (slots == length) {
            return new Gridded(named.name(), startSeconds, step / 1000L, values, length);
        }
        double[] grid = new double[(int) slots];
        Arrays.fill(grid, Double.NaN);
        for (int i = 0; i < length; i++) {
            grid[(int) ((timestamps[i] - first) / step)] = values[i];
        }
        return new Gridded(named.name(), startSeconds, step / 1000L, grid, grid.length);
    }

    /**
     * Refuses a series with a point that is not a whole number of steps after its first, or
     * that shares its time with the point before it. Writing either would move a value in time
     * or lose one.
     */
    private static void requireOnGrid(String name, long[] timestamps, int length, long first, long step)
            throws IOException {
        for (int i = 1; i < length; i++) {
            if ((timestamps[i] - first) % step != 0 || timestamps[i] == timestamps[i - 1]) {
                throw new IOException("Series '" + name + "' has a value at "
                    + TimeFormatUtil.formatForStepSize(timestamps[i], step / 1000L) + " that is not on its " + step / 1000L
                    + "s step, so it cannot be written as Pixie");
            }
        }
    }

    /** The step between every pair of neighbouring points, in milliseconds, or -1 if they are not evenly spaced. */
    private static long evenSpacing(long[] timestamps, int length) {
        long step = timestamps[1] - timestamps[0];
        if (step <= 0) {
            return -1;
        }
        for (int i = 2; i < length; i++) {
            if (timestamps[i] - timestamps[i - 1] != step) {
                return -1;
            }
        }
        return step;
    }
}
