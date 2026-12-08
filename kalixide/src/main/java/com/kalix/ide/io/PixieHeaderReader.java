package com.kalix.ide.io;

import com.kalix.ide.io.pixie.PixieFile;
import com.kalix.ide.utils.EngineNames;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * Reads series names from a Pixie file ({@code .pxy}). Only the file's records are walked;
 * no values are read.
 */
public class PixieHeaderReader {

    /** The series names, sanitised as the engine sanitises them for a {@code data.*} reference. */
    public List<String> readSeriesNames(File file) throws IOException {
        List<String> names = new ArrayList<>();
        for (PixieFile.Series series : PixieFile.open(file).series()) {
            String cleansed = EngineNames.sanitize(series.name());
            if (!cleansed.isEmpty()) {
                names.add(cleansed);
            }
        }
        return names;
    }
}
