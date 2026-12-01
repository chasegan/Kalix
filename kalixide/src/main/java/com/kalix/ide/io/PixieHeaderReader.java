package com.kalix.ide.io;

import com.kalix.ide.io.pixie.PixieFile;
import com.kalix.ide.io.pixie.PixieFormat;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * Reads series names from a Pixie file ({@code .pxy}). Only the file's records are walked;
 * no values are read.
 */
public class PixieHeaderReader implements DataSourceHeaderReader {

    @Override
    public boolean canRead(String fileName) {
        return PixieFormat.isPixieName(fileName);
    }

    @Override
    public List<String> readSeriesNames(File file) throws IOException {
        List<String> names = new ArrayList<>();
        for (PixieFile.Series series : PixieFile.open(file).series()) {
            String cleansed = DataSourceHeaderReader.cleanseName(series.name());
            if (!cleansed.isEmpty()) {
                names.add(cleansed);
            }
        }
        return names;
    }
}
