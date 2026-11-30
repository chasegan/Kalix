package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.DataSet;
import com.kalix.ide.flowviz.data.DatasetSeries;
import com.kalix.ide.flowviz.data.LabelResolver;
import com.kalix.ide.flowviz.data.TimeSeriesData;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

class SeriesFileWriterTest {

    private static final long DAY_MS = 24L * 60 * 60 * 1000;

    @TempDir
    Path dir;

    private static DataSet oneSeries() {
        DataSet data = new DataSet();
        data.addSeries(new DatasetSeries("/data/flows.csv", "flow"),
            new TimeSeriesData(new long[]{0, DAY_MS}, new double[]{1.5, 2.5}));
        return data;
    }

    @Test
    void csvWithoutExtensionGainsOne() throws IOException {
        File written = SeriesFileWriter.write(oneSeries(), dir.resolve("out").toFile(), null, null);
        assertEquals("out.csv", written.getName());
        assertTrue(Files.readString(written.toPath()).contains("1.5"));
    }

    @Test
    void zippedCsvKeepsItsExtension() throws IOException {
        File written = SeriesFileWriter.write(oneSeries(), dir.resolve("out.csv.zip").toFile(), null, null);
        assertEquals("out.csv.zip", written.getName());
        assertTrue(written.isFile());
    }

    @Test
    void aCompressedSourceResultNameIsRefused() {
        File target = dir.resolve("out.res.csv.gz").toFile();
        IllegalArgumentException e = assertThrows(IllegalArgumentException.class,
            () -> SeriesFileWriter.write(oneSeries(), target, null, null));
        assertTrue(e.getMessage().contains("not supported"), e.getMessage());
        assertEquals(0, dir.toFile().list().length, "nothing is written");
    }

    @Test
    void gzippedCsvKeepsItsExtension() throws IOException {
        File written = SeriesFileWriter.write(oneSeries(), dir.resolve("out.csv.gz").toFile(), null, null);
        assertEquals("out.csv.gz", written.getName());
        assertEquals((byte) 0x1f, Files.readAllBytes(written.toPath())[0], "written as gzip");
    }

    @Test
    void twoSeriesWithOneLabelKeepTwoCsvColumns() throws IOException {
        // Two files of the same name, each with a flow column, project to the same label.
        DataSet data = new DataSet();
        data.addSeries(new DatasetSeries("/a/flows.csv", "flow"),
            new TimeSeriesData(new long[]{0, DAY_MS}, new double[]{1.0, 2.0}));
        data.addSeries(new DatasetSeries("/b/flows.csv", "flow"),
            new TimeSeriesData(new long[]{0, DAY_MS}, new double[]{9.0, 8.0}));
        LabelResolver sameLabel = ref -> "flow [flows.csv]";
        File written = SeriesFileWriter.write(data, dir.resolve("out.csv").toFile(), null, sameLabel);
        String[] lines = Files.readString(written.toPath()).split("\\R");
        assertTrue(lines[0].endsWith("flow [flows.csv],flow [flows.csv] (2)"), lines[0]);
        assertTrue(lines[1].endsWith(",1.0,9.0") || lines[1].endsWith(",1,9"), lines[1]);
    }

    @Test
    void pixieWritesOneFile() throws IOException {
        File written = SeriesFileWriter.write(oneSeries(), dir.resolve("out.pxy").toFile(), null, null);
        assertEquals("out.pxy", written.getName());
        assertEquals(1, dir.toFile().list().length, "one file and nothing beside it");
        assertEquals(2, new PixieReader().readAllSeries(written.getPath()).get(0).data().getPointCount());
    }

    @Test
    void theOldPixiePairIsRefused() {
        for (String name : new String[] {"out.pxt", "out.pxb"}) {
            IllegalArgumentException e = assertThrows(IllegalArgumentException.class,
                () -> SeriesFileWriter.write(oneSeries(), dir.resolve(name).toFile(), null, null));
            assertTrue(e.getMessage().contains(".pxy"), e.getMessage());
        }
        assertEquals(0, dir.toFile().list().length, "nothing is written");
    }
}
