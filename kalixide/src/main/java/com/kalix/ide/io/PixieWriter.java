package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.pixie.PixieCodec;
import com.kalix.ide.io.pixie.PixieFileWriter;
import com.kalix.ide.io.pixie.PixieFormat;

import java.io.BufferedOutputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * Writes the IDE's series to a Pixie file ({@code .pxy}). The format itself is written by
 * {@link PixieFileWriter}; this class puts {@link TimeSeriesData} into the shape the format
 * holds.
 *
 * <p>A Pixie file holds values on one regular step, in whole seconds. A series whose
 * missing points were dropped is put back on its grid with NaN in the gaps. A series with no
 * regular step, or a file of series on different steps, is refused.
 */
public class PixieWriter {

    /**
     * The uncompressed size a chunk is kept under, so that writing a large file does not
     * hold all of its blocks in memory at once. The engine's writer uses the same figures.
     */
    private static final long TARGET_CHUNK_BYTES = 128L << 20;
    private static final int MIN_CHUNK_STEPS = 4096;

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
        for (Gridded one : gridded) {
            if (one.stepSeconds != 0 && one.stepSeconds != step) {
                throw new IOException("A Pixie file has one step size, but series '" + one.name
                    + "' has a step of " + one.stepSeconds + "s and another has a step of " + step + "s");
            }
        }

        try (OutputStream out = new BufferedOutputStream(new FileOutputStream(path), 1 << 16)) {
            PixieFileWriter writer = new PixieFileWriter(out, step);
            for (Gridded one : gridded) {
                writer.define(one.name);
            }
            // Series that share a start and a length go in the same chunks. Groups are
            // written in the order their first series appears.
            boolean[] written = new boolean[gridded.size()];
            for (int first = 0; first < gridded.size(); first++) {
                Gridded lead = gridded.get(first);
                if (written[first] || lead.length == 0) {
                    continue;
                }
                List<Integer> group = new ArrayList<>();
                for (int i = first; i < gridded.size(); i++) {
                    Gridded other = gridded.get(i);
                    if (other.startSeconds == lead.startSeconds && other.length == lead.length) {
                        group.add(i);
                        written[i] = true;
                    }
                }
                int[] numbers = group.stream().mapToInt(Integer::intValue).toArray();
                double[][] values = group.stream().map(i -> gridded.get(i).values).toArray(double[][]::new);
                long chunkSteps = Math.max(MIN_CHUNK_STEPS,
                    Math.min(PixieFormat.MAX_CHUNK_STEPS, TARGET_CHUNK_BYTES / (8L * numbers.length)));
                for (int from = 0; from < lead.length; from += (int) chunkSteps) {
                    int to = (int) Math.min(lead.length, from + chunkSteps);
                    writer.writeChunk(lead.startSeconds + from * step, numbers, values, from, to, PixieCodec.DEFAULT);
                }
            }
            writer.finish();
        }
    }

    // The Pixie convention is epoch SECONDS (set by the Rust engine), while TimeSeriesData
    // holds epoch MILLISECONDS. This method is the single ms->s boundary for writing.
    private static Gridded onGrid(NamedSeries named) throws IOException {
        TimeSeriesData series = named.data();
        if (stepMillisOf(series) < 0) {
            // Missing points may have been dropped; put the series back on its grid.
            series = series.densified();
        }
        int length = series.getPointCount();
        if (length == 0) {
            return new Gridded(named.name(), 0, 0, new double[0], 0);
        }
        long firstMillis = series.getFirstTimestamp();
        if (Math.floorMod(firstMillis, 1000L) != 0) {
            throw new IOException("Series '" + named.name()
                + "' does not start on a whole second, so it cannot be written as Pixie");
        }
        long stepMillis = stepMillisOf(series);
        if (stepMillis < 0 || stepMillis % 1000L != 0) {
            throw new IOException("Series '" + named.name()
                + "' is not on a regular step of whole seconds, so it cannot be written as Pixie");
        }
        return new Gridded(named.name(), Math.floorDiv(firstMillis, 1000L), stepMillis / 1000L,
            series.getValues(), length);
    }

    /**
     * The step between every pair of neighbouring points, in milliseconds: 0 for a series of
     * one point or none, which has no step, and -1 if the points are not evenly spaced.
     */
    private static long stepMillisOf(TimeSeriesData series) {
        long[] timestamps = series.getTimestamps();
        int length = series.getPointCount();
        if (length < 2) {
            return 0;
        }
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
