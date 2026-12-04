package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.pixie.PixieCodec;
import com.kalix.ide.io.pixie.PixieFileWriter;
import com.kalix.ide.utils.TimeFormatUtil;

import java.io.BufferedOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Writes the IDE's series to a Pixie file ({@code .pxy}). The format itself is written by
 * {@link PixieFileWriter}; this class puts {@link TimeSeriesData} into the shape the format
 * holds.
 *
 * <p>The file is written beside its name and renamed into place when it is whole
 * ({@link StagedFile}), so a failed write never leaves part of a file under the name.
 *
 * <p>A Pixie file holds values on one regular step, in whole seconds, from a start for each
 * series. {@code TimeSeriesData} holds a timestamp per point and may have dropped its
 * missing points. The file's step is the smallest step that any of the series shows, and
 * every series is put on that grid from its own first point. A point a series does not have
 * is written as NaN. No value is moved in time or changed: a series with a point that is not
 * on the grid is refused.
 */
public class PixieWriter {

    /**
     * A series with gaps may grow to this many values when its gaps are filled, or to
     * {@link #MAX_GROWTH} times its points if that is more. Two points a long way apart would
     * otherwise ask for a grid of any length.
     */
    private static final long MAX_FILLED_VALUES = TimeSeriesData.MAX_DENSIFY_GRID_POINTS;
    private static final long MAX_GROWTH = 8;

    /**
     * Writes {@code seriesList} to a new file at {@code path}, replacing any file there.
     *
     * @throws IOException if a series cannot be held by the format, or the file cannot be written
     */
    public void writeToFile(String path, List<NamedSeries> seriesList) throws IOException {
        if (seriesList == null || seriesList.isEmpty()) {
            throw new IllegalArgumentException("No series data to write");
        }
        // One step for the file: the smallest that any series shows. A series of one point
        // or none shows no step and takes the others'.
        long stepMillis = 0;
        for (NamedSeries named : seriesList) {
            long own = ownStepMillis(named.data());
            if (own > 0 && (stepMillis == 0 || own < stepMillis)) {
                stepMillis = own;
            }
        }
        if (stepMillis % 1000L != 0) {
            throw new IOException("The series have a step of " + stepMillis
                + " ms, which is not whole seconds, so they cannot be written as Pixie");
        }
        List<PixieFileWriter.Series> series = new ArrayList<>();
        for (NamedSeries named : seriesList) {
            series.add(onGrid(named, stepMillis));
        }
        // A Pixie file has no closing record and is valid after any whole record, so a
        // write that failed part-way would leave a shorter file that reads without error.
        // Staged, the file under this name is either the one that was there or all of the
        // new one.
        long stepSeconds = stepMillis / 1000L;
        StagedFile.write(Path.of(path), true, staged -> {
            OutputStream out = new BufferedOutputStream(staged, 1 << 16);
            PixieFileWriter.writeAll(out, stepSeconds, series, PixieCodec.DEFAULT);
            out.flush();
        });
    }

    /**
     * The step a series shows, in milliseconds, or 0 if it shows none. Evenly spaced points
     * show their spacing. Otherwise the step is the series' cadence, if it has one.
     */
    private static long ownStepMillis(TimeSeriesData series) {
        long[] timestamps = series.getTimestamps();
        int length = series.getPointCount();
        if (length < 2) {
            return 0;
        }
        long spacing = timestamps[1] - timestamps[0];
        for (int i = 2; i < length; i++) {
            if (timestamps[i] - timestamps[i - 1] != spacing) {
                return Math.max(0, series.getNominalIntervalMillis());
            }
        }
        return Math.max(0, spacing);
    }

    // The Pixie convention is epoch SECONDS (set by the Rust engine), while TimeSeriesData
    // holds epoch MILLISECONDS. This method is the single ms->s boundary for writing.
    private static PixieFileWriter.Series onGrid(NamedSeries named, long stepMillis) throws IOException {
        TimeSeriesData series = named.data();
        long[] timestamps = series.getTimestamps();
        double[] values = series.getValues();
        int length = series.getPointCount();
        if (length == 0) {
            return new PixieFileWriter.Series(named.name(), 0, new double[0], 0);
        }
        long first = timestamps[0];
        if (Math.floorMod(first, 1000L) != 0) {
            throw new IOException("Series '" + named.name()
                + "' does not start on a whole second, so it cannot be written as Pixie");
        }
        long startSeconds = Math.floorDiv(first, 1000L);
        if (length == 1) {
            return new PixieFileWriter.Series(named.name(), startSeconds, values, 1);
        }

        if (stepMillis <= 0) {
            throw new IOException("Series '" + named.name()
                + "' has no regular step, so it cannot be written as Pixie");
        }
        // Every point must be a whole number of steps after the first, and later than the
        // point before it. Writing any other point would move a value in time or lose one.
        for (int i = 1; i < length; i++) {
            if ((timestamps[i] - first) % stepMillis != 0 || timestamps[i] == timestamps[i - 1]) {
                throw new IOException("Series '" + named.name() + "' has a value at "
                    + TimeFormatUtil.formatForStepSize(timestamps[i], stepMillis / 1000L)
                    + " that is not on the file's step of " + stepMillis / 1000L
                    + "s, so it cannot be written as Pixie");
            }
        }
        long slots = (timestamps[length - 1] - first) / stepMillis + 1;
        if (slots == length) {
            return new PixieFileWriter.Series(named.name(), startSeconds, values, length);
        }
        if (slots > Math.max(MAX_FILLED_VALUES, MAX_GROWTH * length)) {
            throw new IOException("Series '" + named.name() + "' would hold " + slots
                + " values once its gaps are filled, which is too many to write as Pixie");
        }
        double[] grid = new double[(int) slots];
        Arrays.fill(grid, Double.NaN);
        for (int i = 0; i < length; i++) {
            grid[(int) ((timestamps[i] - first) / stepMillis)] = values[i];
        }
        return new PixieFileWriter.Series(named.name(), startSeconds, grid, grid.length);
    }
}
