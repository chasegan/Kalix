package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.DataSet;
import com.kalix.ide.flowviz.data.LabelResolver;
import com.kalix.ide.flowviz.data.SeriesRef;
import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.flowviz.transform.PlotType;
import com.kalix.ide.io.pixie.PixieFormat;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * Writes a data set's series as CSV, compressed CSV or Pixie, chosen by the file's extension
 * (the extension is the format, as in every Kalix save dialog). Shared by the plot's
 * "Save Data" and the Run Manager's derived series save.
 */
public final class SeriesFileWriter {

    private SeriesFileWriter() {
    }

    /** Whether {@code file} names the Pixie format. */
    public static boolean isPixie(File file) {
        return PixieFormat.isPixieName(file.getName());
    }

    /**
     * Writes {@code dataSet} to {@code file}: Pixie for {@code .pxy}, otherwise CSV,
     * compressed when the name ends {@code .csv.zip} or {@code .csv.gz} and given {@code .csv}
     * when it has none. Series are named by {@code labels}. Returns the file written.
     */
    public static File write(DataSet dataSet, File file, PlotType plotType, LabelResolver labels)
            throws IOException {
        if (PixieFormat.isOldPixieName(file.getName())) {
            throw new IllegalArgumentException(
                "The old Pixie format (.pxt and .pxb) can't be written. Save as .pxy, .csv, .csv.zip or .csv.gz.");
        }
        if (isPixie(file)) {
            List<NamedSeries> series = new ArrayList<>();
            for (SeriesRef ref : dataSet.getSeriesRefs()) {
                TimeSeriesData data = dataSet.getSeries(ref);
                if (data != null) {
                    series.add(new NamedSeries(labels != null ? labels.labelFor(ref) : String.valueOf(ref), data));
                }
            }
            new PixieWriter().writeToFile(file.getAbsolutePath(), series);
            return file;
        }
        String name = file.getName();
        // ".res.csv" before ".csv", which would otherwise swallow it.
        if (SourceResCsvFormat.isResCsv(name)) {
            throw new IllegalArgumentException(
                "Source result CSV (.res.csv) can't be written here. Save as .csv, .csv.zip, .csv.gz or .pxy.");
        }
        if (CompressedCsvFormat.isCompressedSourceResult(name)) {
            throw new IllegalArgumentException(CompressedCsvFormat.COMPRESSED_SOURCE_RESULT_NOT_SUPPORTED);
        }
        if (!CompressedCsvFormat.isCsvOrCompressedCsv(name)) {
            file = new File(file.getAbsolutePath() + ".csv");
        }
        TimeSeriesCsvExporter.export(dataSet, file, plotType, labels);
        return file;
    }
}
