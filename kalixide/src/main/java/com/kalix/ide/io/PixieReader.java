package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.pixie.PixieFile;

import java.io.File;
import java.io.IOException;
import java.time.Instant;
import java.time.LocalDateTime;
import java.time.ZoneOffset;
import java.util.ArrayList;
import java.util.List;

/**
 * Reads a Pixie file ({@code .pxy}) into the IDE's series types. The format itself is read
 * by {@link PixieFile}; this class turns its series into {@link TimeSeriesData}.
 *
 * <p>A Pixie file holds values on a regular step from a start, in epoch seconds.
 * {@code TimeSeriesData} holds a timestamp per point in epoch milliseconds, and the
 * conversion happens here, once.
 */
public class PixieReader {

    /**
     * Reads every series of the file. Each result pairs the series name with nameless
     * {@link TimeSeriesData}; the caller builds the {@code SeriesRef} identity.
     */
    public List<NamedSeries> readAllSeries(String path) throws IOException {
        PixieFile file = PixieFile.open(new File(path));
        List<double[]> values = file.readAllValues();
        List<NamedSeries> result = new ArrayList<>();
        for (int index = 0; index < values.size(); index++) {
            PixieFile.Series series = file.series().get(index);
            // Split dotted series names (e.g. "node.x.dsflow" from a saved run) into
            // hierarchy segments so reloaded Pixie results nest like the run, matching CSV.
            result.add(NamedSeries.dotted(series.name(), toTimeSeriesData(file, index, values.get(index))));
        }
        return result;
    }

    /** Reads the first series named {@code seriesName}. */
    public TimeSeriesData readSeries(String path, String seriesName) throws IOException {
        PixieFile file = PixieFile.open(new File(path));
        for (int index = 0; index < file.series().size(); index++) {
            if (seriesName.equals(file.series().get(index).name())) {
                return readSeries(file, index);
            }
        }
        throw new IOException("Series not found: " + seriesName);
    }

    /** Reads the series numbered {@code index} of an open file. */
    public static TimeSeriesData readSeries(PixieFile file, int index) throws IOException {
        return toTimeSeriesData(file, index, file.readValues(index));
    }

    /** The file's series, without reading any values. */
    public List<SeriesInfo> getSeriesInfo(String path) throws IOException {
        return seriesInfo(PixieFile.open(new File(path)));
    }

    /** The series of an open file, without reading any values. */
    public static List<SeriesInfo> seriesInfo(PixieFile file) {
        List<SeriesInfo> result = new ArrayList<>();
        long step = file.stepSeconds();
        for (int index = 0; index < file.series().size(); index++) {
            PixieFile.Series series = file.series().get(index);
            SeriesInfo info = new SeriesInfo();
            info.index = index;
            info.name = series.name();
            info.pointCount = series.length();
            info.timestepSeconds = step;
            if (series.startSeconds().isPresent()) {
                long start = series.startSeconds().getAsLong();
                info.startTime = dateTime(start);
                info.endTime = dateTime(start + (series.length() - 1) * step);
            }
            result.add(info);
        }
        return result;
    }

    private static LocalDateTime dateTime(long epochSeconds) {
        return LocalDateTime.ofInstant(Instant.ofEpochSecond(epochSeconds), ZoneOffset.UTC);
    }

    private static TimeSeriesData toTimeSeriesData(PixieFile file, int index, double[] values) {
        // The file gives a start and a step in epoch seconds; TimeSeriesData holds
        // epoch milliseconds per point.
        long[] timestamps = new long[values.length];
        long start = file.series().get(index).startSeconds().orElse(0) * 1000L;
        long step = file.stepSeconds() * 1000L;
        for (int i = 0; i < timestamps.length; i++) {
            timestamps[i] = start + i * step;
        }
        // Both arrays are ours alone, so hand them over rather than have them copied.
        return TimeSeriesData.adopting(timestamps, values);
    }

    /** What a Pixie file says about one series, without its values. */
    public static class SeriesInfo {
        /** The series' number in the file, from 0. */
        public int index;
        public String name;
        public int pointCount;
        /** Time of the first value, or null for an empty series. */
        public LocalDateTime startTime;
        /** Time of the last value, or null for an empty series. */
        public LocalDateTime endTime;
        public long timestepSeconds;

        @Override
        public String toString() {
            return String.format("SeriesInfo{name='%s', points=%d, start=%s, end=%s, timestep=%ds}",
                name, pointCount, startTime, endTime, timestepSeconds);
        }
    }
}
