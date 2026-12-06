package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CyclicBarrier;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

class PixieStoreTest {

    @TempDir
    Path tempDir;

    private final PixieStore store = new PixieStore();

    @Test
    void openListsTheIndexAndGetDecodesEachSeries() throws Exception {
        List<NamedSeries> written = List.of(
            new NamedSeries("node.a.dsflow", daily(10, 1.0)),
            new NamedSeries("node.b.dsflow", daily(400, 2.0)));
        File pxt = write("pair", written);

        List<PixieSeriesKey> keys = store.open(pxt);
        assertEquals(2, keys.size());
        assertEquals(List.of("node.a.dsflow", "node.b.dsflow"),
            keys.stream().map(k -> store.info(k).name()).toList());
        assertEquals(400, store.info(keys.get(1)).pointCount());

        for (int i = 0; i < keys.size(); i++) {
            TimeSeriesData data = await(store.get(keys.get(i)));
            assertArrayEquals(written.get(i).data().getTimestamps(), data.getTimestamps());
            assertArrayEquals(written.get(i).data().getValues(), data.getValues(), 0.0);
        }
    }

    /** The issue's guard: opening walks the records and must not read, or depend on, the values. */
    @Test
    void openReadsOnlyTheRecords() throws Exception {
        File pxt = write("lazy", List.of(new NamedSeries("s", daily(10, 1.0))));
        // Damage one byte inside the only block. Its checksum is in the chunk record,
        // which is intact, so the damage shows only when the block is read.
        byte[] bytes = Files.readAllBytes(pxt.toPath());
        bytes[bytes.length - 3] ^= 0x10; // the file ends with the block
        Files.write(pxt.toPath(), bytes);

        List<PixieSeriesKey> keys = store.open(pxt);
        assertEquals("s", store.info(keys.get(0)).name());
        ExecutionException e = assertThrows(ExecutionException.class, () -> await(store.get(keys.get(0))));
        assertInstanceOf(IOException.class, e.getCause());
    }

    @Test
    void repeatRequestsShareOneDecodedSeries() throws Exception {
        File pxt = write("cached", List.of(new NamedSeries("s", daily(10, 1.0))));
        PixieSeriesKey key = store.open(pxt).get(0);

        TimeSeriesData first = await(store.get(key));
        assertSame(first, await(store.get(key)), "held series is served from the cache");
    }

    @Test
    void reopeningAnUnchangedFileKeepsItsKeysAndItsCache() throws Exception {
        File pxt = write("again", List.of(new NamedSeries("s", daily(10, 1.0))));

        PixieSeriesKey first = store.open(pxt).get(0);
        TimeSeriesData data = await(store.get(first));
        PixieSeriesKey second = store.open(new File(pxt.getParentFile(), "./" + pxt.getName())).get(0);

        assertEquals(first, second);
        assertSame(data, await(store.get(second)), "re-opening an unchanged file keeps what was decoded");
    }

    @Test
    void theOldPairIsRefusedByName() {
        for (String name : List.of("old.pxt", "old.pxb")) {
            IOException e = assertThrows(IOException.class, () -> store.open(tempDir.resolve(name).toFile()));
            assertTrue(e.getMessage().contains("kalix convert"), e.getMessage());
        }
    }

    @Test
    void aRewrittenFileFailsStaleUntilReopened() throws Exception {
        File pxt = write("rewritten", List.of(new NamedSeries("s", daily(10, 1.0))));
        PixieSeriesKey key = store.open(pxt).get(0);

        write("rewritten", List.of(new NamedSeries("s", daily(5, 9.0))));
        bumpModified(pxt);

        ExecutionException stale = assertThrows(ExecutionException.class, () -> await(store.get(key)));
        assertInstanceOf(PixieStore.StaleFileException.class, stale.getCause());

        PixieSeriesKey reopened = store.open(pxt).get(0);
        TimeSeriesData fresh = await(store.get(reopened));
        assertEquals(5, fresh.getPointCount());
        assertEquals(36.0, fresh.getValues()[4], 0.0);
    }

    /** A cache hit is checked against the file just as a decode is. */
    @Test
    void cachedSeriesFailsStaleAfterRewrite() throws Exception {
        File pxt = write("cached-stale", List.of(new NamedSeries("s", daily(10, 1.0))));
        PixieSeriesKey key = store.open(pxt).get(0);
        assertEquals(10, await(store.get(key)).getPointCount(), "decoded, and now cached");

        write("cached-stale", List.of(new NamedSeries("s", daily(5, 9.0))));
        bumpModified(pxt);

        ExecutionException stale = assertThrows(ExecutionException.class, () -> await(store.get(key)));
        assertInstanceOf(PixieStore.StaleFileException.class, stale.getCause());
    }

    /**
     * One window re-opening a rewritten pair must not retarget another window's keys:
     * here the rewrite swaps the series, so an old key's index now holds a different one.
     */
    @Test
    void reopeningAChangedPairMakesOldKeysStaleRatherThanRetargetingThem() throws Exception {
        File pxt = write("retarget", List.of(
            new NamedSeries("a", daily(10, 1.0)), new NamedSeries("b", daily(10, 2.0))));
        List<PixieSeriesKey> old = store.open(pxt);

        write("retarget", List.of(
            new NamedSeries("b", daily(10, 2.0)), new NamedSeries("a", daily(10, 1.0))));
        bumpModified(pxt);
        List<PixieSeriesKey> fresh = store.open(pxt);
        assertEquals("b", store.info(fresh.get(0)).name(), "the re-opening window sees the new index");

        ExecutionException stale = assertThrows(ExecutionException.class, () -> await(store.get(old.get(0))));
        assertInstanceOf(PixieStore.StaleFileException.class, stale.getCause(),
            "an old key must not resolve to series b now sitting at its index");
        assertThrows(IllegalArgumentException.class, () -> store.info(old.get(0)));
    }

    /**
     * Windows opening the same unchanged pair at the same moment must share one index:
     * installing one entry per open would make all but the last caller's keys stale
     * although nothing changed on disk.
     */
    @Test
    void concurrentOpensOfAnUnchangedPairShareOneIndex() throws Exception {
        File pxt = write("concurrent", List.of(
            new NamedSeries("a", daily(10, 1.0)), new NamedSeries("b", daily(10, 2.0))));
        int threads = 8;
        ExecutorService pool = Executors.newFixedThreadPool(threads);
        try {
            for (int round = 0; round < 50; round++) {
                PixieStore fresh = new PixieStore();
                CyclicBarrier start = new CyclicBarrier(threads);
                List<Future<List<PixieSeriesKey>>> opens = new ArrayList<>();
                for (int t = 0; t < threads; t++) {
                    opens.add(pool.submit(() -> {
                        start.await();
                        return fresh.open(pxt);
                    }));
                }
                List<PixieSeriesKey> first = opens.get(0).get(10, TimeUnit.SECONDS);
                for (Future<List<PixieSeriesKey>> open : opens) {
                    List<PixieSeriesKey> keys = open.get(10, TimeUnit.SECONDS);
                    assertEquals(first, keys, "round " + round + ": every opener gets the same keys");
                    assertEquals("b", fresh.info(keys.get(1)).name(), "and none of them is stale");
                }
            }
        } finally {
            pool.shutdownNow();
        }
    }

    /** Issue #437: a file nobody holds a key to is forgotten, records and all. */
    @Test
    void aFileIsForgottenWhenItsLastKeyIsDropped() throws Exception {
        File dropped = write("dropped", List.of(new NamedSeries("s", daily(10, 1.0))));
        File kept = write("kept", List.of(new NamedSeries("s", daily(10, 1.0))));
        List<PixieSeriesKey> droppedKeys = store.open(dropped);
        await(store.get(droppedKeys.get(0)));
        List<PixieSeriesKey> keptKeys = store.open(kept);
        assertTrue(store.isOpen(dropped));
        assertEquals(2, store.fileCount());

        droppedKeys = null;

        assertTrue(becomesTrue(() -> !store.isOpen(dropped)), "the file with no keys is forgotten");
        assertTrue(becomesTrue(() -> store.fileCount() == 1), "and the store keeps no place for it");
        assertTrue(store.isOpen(kept));
        assertEquals(9.0, await(store.get(keptKeys.get(0))).getValues()[9]);
    }

    /** One holder letting go of its keys never closes the file under another. */
    @Test
    void aFileStaysOpenWhileOneOfItsKeysIsHeld() throws Exception {
        File pxt = write("shared", List.of(
            new NamedSeries("a", daily(10, 1.0)), new NamedSeries("b", daily(10, 2.0))));
        List<PixieSeriesKey> first = store.open(pxt);
        PixieSeriesKey second = store.open(pxt).get(1);

        first = null;
        collect();

        assertTrue(store.isOpen(pxt));
        assertEquals("b", store.info(second).name());
        assertEquals(18.0, await(store.get(second)).getValues()[9]);
        assertEquals(second, store.open(pxt).get(1), "and a later open is the same opening");
    }

    /**
     * A key from before a file changed stays stale after the later opening has been
     * forgotten. The store judges a key by the key's own records, so it never has to
     * call a file that someone still holds a key to "not open".
     */
    @Test
    void anOldKeyIsStaleAfterTheNewerOpeningIsForgotten() throws Exception {
        File pxt = write("rewritten", List.of(new NamedSeries("s", daily(10, 1.0))));
        PixieSeriesKey old = store.open(pxt).get(0);
        write("rewritten", List.of(new NamedSeries("s", daily(20, 3.0))));
        bumpModified(pxt);
        long newer = store.open(pxt).get(0).generation();
        assertTrue(newer > old.generation());

        assertTrue(becomesTrue(() -> !store.isOpen(pxt)), "the newer opening, held by nobody, is forgotten");

        ExecutionException stale = assertThrows(ExecutionException.class, () -> await(store.get(old)));
        assertInstanceOf(PixieStore.StaleFileException.class, stale.getCause());
        assertThrows(IllegalArgumentException.class, () -> store.info(old));
        assertTrue(store.open(pxt).get(0).generation() > newer, "and the file opens again as a new reading");
    }

    /** A file that was forgotten opens again as a new reading. */
    @Test
    void aForgottenFileOpensAgain() throws Exception {
        File pxt = write("again", List.of(new NamedSeries("s", daily(10, 1.0))));
        long generation = store.open(pxt).get(0).generation();
        assertTrue(becomesTrue(() -> !store.isOpen(pxt)));

        PixieSeriesKey key = store.open(pxt).get(0);

        assertTrue(key.generation() > generation);
        assertEquals(9.0, await(store.get(key)).getValues()[9]);
        assertEquals(1, store.fileCount());
    }

    /** A file with its series defined and no values yet opens as empty series. */
    @Test
    void aFileOfDefinitionsAloneOpensAsEmptySeries() throws Exception {
        File pxt = write("defined", List.of(new NamedSeries("s", daily(10, 1.0))));
        byte[] bytes = Files.readAllBytes(pxt.toPath());
        // The header is 20 bytes and the one define record is 1 + 4 + 1 + 4 bytes.
        Files.write(pxt.toPath(), Arrays.copyOf(bytes, 30));

        PixieSeriesKey key = store.open(pxt).get(0);
        assertEquals("s", store.info(key).name());
        assertEquals(0, store.info(key).pointCount());
        assertEquals(0, await(store.get(key)).getPointCount());
    }

    @Test
    void aMissingFileIsRefusedOnOpen() {
        assertThrows(IOException.class, () -> store.open(tempDir.resolve("absent.pxy").toFile()));
    }

    /** A check that takes the garbage collector's say. */
    private interface Check {
        boolean holds() throws Exception;
    }

    /** Whether {@code check} comes to hold within a few seconds of asking for a collection. */
    private static boolean becomesTrue(Check check) throws Exception {
        for (int attempt = 0; attempt < 100; attempt++) {
            collect();
            if (check.holds()) {
                return true;
            }
            Thread.sleep(50);
        }
        return false;
    }

    private static void collect() {
        System.gc();
    }

    private File write(String name, List<NamedSeries> series) throws Exception {
        String base = tempDir.resolve(name).toString();
        new PixieWriter().writeToFile(base + ".pxy", series);
        return new File(base + ".pxy");
    }

    /** Rewrites can land within the filesystem's timestamp resolution; make the change visible. */
    private static void bumpModified(File file) {
        file.setLastModified(System.currentTimeMillis() + 10_000);
    }

    private static TimeSeriesData await(CompletableFuture<TimeSeriesData> future) throws Exception {
        return future.get(10, TimeUnit.SECONDS);
    }

    private static TimeSeriesData daily(int days, double scale) {
        LocalDateTime[] times = new LocalDateTime[days];
        double[] values = new double[days];
        for (int i = 0; i < days; i++) {
            times[i] = LocalDateTime.of(2020, 1, 1, 0, 0).plusDays(i);
            values[i] = scale * i;
        }
        return new TimeSeriesData(times, values);
    }
}
