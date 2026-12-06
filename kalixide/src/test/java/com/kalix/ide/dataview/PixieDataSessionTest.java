package com.kalix.ide.dataview;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.NamedSeries;
import com.kalix.ide.io.PixieStore;
import com.kalix.ide.io.PixieWriter;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.function.BooleanSupplier;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Pins the decode-once pixie session: the union time index over mixed time
 * bases (absent cells blank, stored NaN spelled NaN), the pre-decode row and
 * memory gates, and the honest refusal when the binary half is missing.
 */
class PixieDataSessionTest {

    @TempDir
    Path tempDir;

    private static void await(String what, BooleanSupplier condition) {
        long deadline = System.currentTimeMillis() + 10_000;
        while (!condition.getAsBoolean()) {
            if (System.currentTimeMillis() > deadline) {
                throw new AssertionError("Timed out waiting for: " + what);
            }
            try {
                Thread.sleep(5);
            } catch (InterruptedException e) {
                throw new AssertionError(e);
            }
        }
    }

    private static TimeSeriesData daily(LocalDateTime start, double... values) {
        LocalDateTime[] times = new LocalDateTime[values.length];
        for (int i = 0; i < values.length; i++) {
            times[i] = start.plusDays(i);
        }
        return new TimeSeriesData(times, values);
    }

    private File writePixie(String name, List<NamedSeries> series) throws IOException {
        String base = tempDir.resolve(name).toString();
        new PixieWriter().writeToFile(base + ".pxy", series);
        return new File(base + ".pxy");
    }

    private static PixieDataSession openLoaded(File pxt, long limit) {
        PixieDataSession session = new PixieDataSession(pxt, () -> limit);
        await("decode", session::isLoaded);
        return session;
    }

    private static PixieDataSession openLoaded(File pxt, long limit, long memoryBudget) {
        PixieDataSession session = new PixieDataSession(pxt, () -> limit, () -> memoryBudget);
        await("decode", session::isLoaded);
        return session;
    }

    @Test
    void alignedSeriesDecodeIntoOneGrid() throws IOException {
        File pxt = writePixie("aligned", List.of(
            new NamedSeries("flow", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0, 2.5, 3.0)),
            new NamedSeries("level", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 10.0, 20.0, 30.0))));
        PixieDataSession session = openLoaded(pxt, 1000);
        assertNull(session.refusal());
        assertEquals(2, session.seriesCount());
        assertEquals(3, session.rowCount());
        assertEquals("2020-01-01", session.dateText(0));
        assertEquals("1", session.cellText(0, 0), "whole values spell without .0");
        assertEquals("2.5", session.cellText(1, 0));
        assertEquals("30", session.cellText(2, 1));
        session.dispose();
    }

    /**
     * A file open in the viewer stays open in the store, so another window that loads it
     * is given the series the viewer already holds and not a second copy of each.
     */
    @Test
    void aFileOpenInTheViewerIsNotDecodedAgainForAnotherWindow() throws Exception {
        File pxt = writePixie("shared", List.of(
            new NamedSeries("flow", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0, 2.5, 3.0))));
        PixieDataSession session = openLoaded(pxt, 1000);
        for (int i = 0; i < 5; i++) {
            System.gc();
            Thread.sleep(20);
        }

        PixieStore store = PixieStore.shared();
        TimeSeriesData elsewhere = store.get(store.open(pxt).get(0)).get(10, TimeUnit.SECONDS);

        assertSame(session.decodedSeries().get(0).data(), elsewhere);
        session.dispose();
    }

    @Test
    void mixedTimeBasesUnionWithBlanks() throws IOException {
        File pxt = writePixie("mixed", List.of(
            new NamedSeries("a", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0, 2.0, 3.0)),
            new NamedSeries("b", daily(LocalDateTime.of(2020, 1, 2, 0, 0), 20.0, 30.0))));
        PixieDataSession session = openLoaded(pxt, 1000);
        assertEquals(3, session.rowCount(), "union of Jan 1-3");
        assertEquals("", session.cellText(0, 1), "b has no Jan 1: absent, not NaN");
        assertEquals("20", session.cellText(1, 1));
        assertEquals("3", session.cellText(2, 0));
        session.dispose();
    }

    @Test
    void storedNanSpellsNanNotBlank() throws IOException {
        File pxt = writePixie("gappy", List.of(
            new NamedSeries("flow", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0, Double.NaN))));
        PixieDataSession session = openLoaded(pxt, 1000);
        assertEquals("NaN", session.cellText(1, 0), "a stored gap is data about missingness");
        session.dispose();
    }

    @Test
    void gateRefusesBeforeDecoding() throws IOException {
        File pxt = writePixie("big", List.of(
            new NamedSeries("flow", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1, 2, 3, 4, 5))));
        PixieDataSession session = openLoaded(pxt, 4);
        assertTrue(session.refusal().contains("5 rows exceeds"), "5 rows over a 4-row limit");
        assertEquals(0, session.rowCount(), "nothing was decoded");
        session.dispose();
    }

    @Test
    void manyShortSeriesAreNotRefusedBySummingThem() throws IOException {
        // A real results file: many series, each modest. The gate counts ROWS
        // (the longest series), not the sum — summing refused a 145-series
        // daily file whose table is only 47k rows.
        List<NamedSeries> wide = new java.util.ArrayList<>();
        for (int i = 0; i < 12; i++) {
            wide.add(new NamedSeries("node.n" + i + ".flow",
                daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1, 2, 3, 4, 5)));
        }
        PixieDataSession session = openLoaded(writePixie("wide", wide), 10);
        assertNull(session.refusal(), "60 values across 12 series is 5 rows, under a 10-row limit");
        assertEquals(5, session.rowCount());
        assertEquals(12, session.seriesCount());
        session.dispose();
    }

    /**
     * Issue #430: a file both long and wide passes the row limit yet cannot fit in
     * memory whole. The memory gate refuses it before decoding, and points at the
     * Run Manager, which can plot its series one at a time.
     */
    @Test
    void memoryGateRefusesAFileTooBigToDecodeWhole() throws IOException {
        File pxt = writePixie("wideAndLong", twelveSeriesOfFiveRows());
        // 60 points x 25 bytes + the longest series' 5 x 8 = 1,540 bytes estimated.
        PixieDataSession session = openLoaded(pxt, 1000, 1539);
        assertTrue(session.refusal().contains("12 series of up to 5 rows"), session.refusal());
        assertTrue(session.refusal().contains("Run Manager"), session.refusal());
        assertEquals(0, session.rowCount(), "nothing was decoded");
        session.dispose();
    }

    @Test
    void memoryGateAdmitsAFileWithinBudget() throws IOException {
        File pxt = writePixie("withinBudget", twelveSeriesOfFiveRows());
        PixieDataSession session = openLoaded(pxt, 1000, 1540);
        assertNull(session.refusal());
        assertEquals(12, session.seriesCount());
        assertEquals(5, session.rowCount());
        session.dispose();
    }

    private static List<NamedSeries> twelveSeriesOfFiveRows() {
        List<NamedSeries> wide = new java.util.ArrayList<>();
        for (int i = 0; i < 12; i++) {
            wide.add(new NamedSeries("node.n" + i + ".flow",
                daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1, 2, 3, 4, 5)));
        }
        return wide;
    }

    @Test
    void aShrinkingReloadNeverExposesANarrowerSnapshotEarly() throws Exception {
        // The crash this pins: publishing the new snapshot off-EDT let a repaint
        // read a shorter series list through JTable's still-stale column model.
        File pxt = writePixie("shrink", List.of(
            new NamedSeries("a", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0)),
            new NamedSeries("b", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 2.0))));
        PixieDataSession session = openLoaded(pxt, 1000);
        assertEquals(2, session.seriesCount());

        String base = pxt.getAbsolutePath().substring(0, pxt.getAbsolutePath().length() - 4);
        new PixieWriter().writeToFile(base + ".pxy", List.of(
            new NamedSeries("a", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 9.0))));
        session.reloadFromDisk();

        // Off the EDT the visible width must not shrink; the swap is published
        // on the EDT, in the same runnable that tells views to re-read.
        long deadline = System.currentTimeMillis() + 8000;
        while (session.seriesCount() == 2) {
            assertEquals("2", session.cellText(0, 1), "the old grid stays whole until the swap");
            if (System.currentTimeMillis() > deadline) {
                throw new AssertionError("timed out waiting for the EDT swap");
            }
            Thread.sleep(5);
            javax.swing.SwingUtilities.invokeAndWait(() -> { });
        }
        assertEquals(1, session.seriesCount());
        assertEquals("9", session.cellText(0, 0));
        session.dispose();
    }

    @Test
    void aDamagedFileIsRefused() throws IOException {
        File pxt = writePixie("damaged", List.of(
            new NamedSeries("flow", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0))));
        // The last byte is in a block, so its checksum no longer matches.
        byte[] bytes = java.nio.file.Files.readAllBytes(pxt.toPath());
        bytes[bytes.length - 1] ^= (byte) 0xFF;
        java.nio.file.Files.write(pxt.toPath(), bytes);
        PixieDataSession session = openLoaded(pxt, 1000);
        assertTrue(session.refusal().startsWith("Pixie read failed"), session.refusal());
        session.dispose();
    }

    @Test
    void reloadPicksUpARewrittenFile() throws IOException {
        File pxt = writePixie("rewrite", List.of(
            new NamedSeries("flow", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0))));
        PixieDataSession session = openLoaded(pxt, 1000);
        assertEquals(1, session.rowCount());

        String base = pxt.getAbsolutePath().substring(0, pxt.getAbsolutePath().length() - 4);
        new PixieWriter().writeToFile(base + ".pxy", List.of(
            new NamedSeries("flow", daily(LocalDateTime.of(2020, 1, 1, 0, 0), 1.0, 2.0))));
        session.reloadFromDisk();
        await("re-decode", () -> session.rowCount() == 2);
        assertEquals("2", session.cellText(1, 0));
        session.dispose();
    }
}
