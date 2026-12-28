package com.kalix.ide.filedialog;

import org.junit.jupiter.api.Test;

import java.util.Arrays;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;

/** Pins the shared CSV filters every data dialog offers. */
class FileDialogFilterTest {

    @Test
    void csvThenListsPlainThenEachCompressedFormatThenTheRest() {
        FileDialogFilter pixie = FileDialogFilter.of("Pixie Files (*.pxy)", "pxy");
        List<String> labels = Arrays.stream(FileDialogFilter.csvThen(pixie)).map(FileDialogFilter::label).toList();
        assertEquals(List.of("CSV Files (*.csv)", "Zipped CSV (*.csv.zip)", "Gzipped CSV (*.csv.gz)",
            "Pixie Files (*.pxy)"), labels);
    }
}
