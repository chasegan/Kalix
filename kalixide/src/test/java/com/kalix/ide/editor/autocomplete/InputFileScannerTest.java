package com.kalix.ide.editor.autocomplete;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.fail;

/**
 * The {@code [data]} path popup must offer what {@code [data]} accepts: CSVs and Pixie
 * files. The old Pixie pair is not offered, because the engine refuses it — offering it
 * would be offering a mistake.
 */
class InputFileScannerTest {

    /**
     * The scan is deliberately asynchronous (the popup never blocks on the
     * filesystem), so the first call returns the empty initial listing and
     * queues the walk. Poll until it lands.
     */
    private static List<String> scannedPaths(Path dir) throws Exception {
        InputFileScanner scanner = new InputFileScanner(dir::toFile);
        try {
            for (int attempt = 0; attempt < 100; attempt++) {
                List<String> paths = scanner.getRelativePathsAndRefresh();
                if (!paths.isEmpty()) {
                    return paths;
                }
                Thread.sleep(20);
            }
            fail("scan did not complete within 2s");
            return List.of(); // unreachable
        } finally {
            scanner.dispose();
        }
    }

    @Test
    void offersPixieAndCsvButNeverTheOldPair(@TempDir Path dir) throws Exception {
        Files.writeString(dir.resolve("climate.csv"), "date,value\n");
        Files.writeString(dir.resolve("gaugings.pxy"), "pixie");
        Files.writeString(dir.resolve("old.pxt"), "index");
        Files.writeString(dir.resolve("old.pxb"), "values");

        List<String> paths = scannedPaths(dir);

        assertTrue(paths.contains("climate.csv"), "CSV should be offered: " + paths);
        assertTrue(paths.contains("gaugings.pxy"), ".pxy should be offered: " + paths);
        assertTrue(paths.stream().noneMatch(p -> p.endsWith(".pxt") || p.endsWith(".pxb")),
                "the old pair must never be offered: " + paths);
    }

    @Test
    void findsPixieInSubdirectories(@TempDir Path dir) throws Exception {
        Path sub = dir.resolve("data");
        Files.createDirectory(sub);
        Files.writeString(sub.resolve("climate.pxy"), "pixie");

        List<String> paths = scannedPaths(dir);

        // Forward slashes regardless of platform.
        assertTrue(paths.contains("data/climate.pxy"), "expected nested .pxy: " + paths);
    }

    @Test
    void ignoresUnrelatedExtensions(@TempDir Path dir) throws Exception {
        Files.writeString(dir.resolve("model.ini"), "[data]\n");
        Files.writeString(dir.resolve("climate.pxy"), "pixie");

        List<String> paths = scannedPaths(dir);

        assertTrue(paths.stream().noneMatch(p -> p.endsWith(".ini")),
                "only data files should be offered: " + paths);
    }
}
