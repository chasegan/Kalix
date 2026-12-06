package com.kalix.ide.io;

import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.pixie.PixieFile;
import com.kalix.ide.io.pixie.PixieFormat;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.File;
import java.io.IOException;
import java.lang.ref.SoftReference;
import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * A static, shared store of open Pixie files that serves series lazily.
 *
 * <p>{@link #open} walks only the file's records; nothing is decoded until a
 * caller asks for a series with {@link #get}, which decodes that one series' blocks
 * (via {@link PixieReader#readSeries(PixieFile, int)}) on a background thread. So
 * opening costs the size of the records, not of the values, and a file that several
 * windows hold keys to at once is decoded once.
 *
 * <p><b>Memory.</b> Decoded series are cached behind {@link SoftReference}s. A series
 * stays in memory for as long as any caller holds it (a plot, a stats tab); once none
 * does, it stays cached while its file is open and the heap has room, and the GC may
 * clear it before it would otherwise run out of memory. A cleared series is simply decoded again on the
 * next request. Callers must therefore not keep their own long-lived strong caches of
 * decoded data, or nothing can be reclaimed; they should hold a {@link PixieSeriesKey}
 * and ask the store.
 *
 * <p><b>Files no longer in use.</b> A file stays open for as long as any caller holds a
 * key from its latest opening. Each key holds the entry it came from and the store holds
 * the entry weakly, so once the last key is dropped, the garbage collector is free to take
 * the records and whatever was decoded from them (issue #437). When it does is its own
 * choice. A window that still holds keys is never affected by another window letting go
 * of its own, and there is nothing to close. A window that holds every series of a file
 * for a long time (the data viewer) keeps its keys too, so that a second window is given
 * the same decoded series. A window that drops its keys after loading (FlowViz) leaves
 * nothing behind for a second window to share.
 *
 * <p><b>Changed files.</b> The records are only valid for the bytes they were read from.
 * {@link #open} stamps the file's size and modification time, and every request
 * checks the stamp first, whether it is served from the cache or decoded: if the file
 * has changed, the request fails with {@link StaleFileException} rather than handing
 * out data decoded from the old bytes or decoding the new bytes against the old
 * offsets. The caller re-opens the file to pick up the new records. (A rewrite within
 * the filesystem's timestamp resolution that also keeps the size slips past the
 * stamp; each block's checksum is the backstop.)
 *
 * <p>Thread-safe. Futures from {@link #get} complete on the store's decode thread;
 * callers hop to the EDT themselves.
 */
public final class PixieStore {

    private static final Logger logger = LoggerFactory.getLogger(PixieStore.class);

    /** A request against a file that has changed on disk since {@link #open}. */
    public static final class StaleFileException extends IOException {
        StaleFileException(File file) {
            super("Pixie file has changed since it was opened: " + file.getName());
        }
    }

    private static final PixieStore SHARED = new PixieStore();

    /** The IDE-wide store. */
    public static PixieStore shared() {
        return SHARED;
    }

    /** Size and modification time of a file. */
    private record Stamp(long size, long modified) {
        static Stamp of(File file) {
            return new Stamp(file.length(), file.lastModified());
        }
    }

    /**
     * One open file: its records, the generation and stamp they were read under, and
     * what has been decoded from it.
     */
    static final class Entry {
        final File file;
        final PixieFile records;
        final long generation;
        final Stamp stamp;
        final List<PixieReader.SeriesInfo> series; // by series number
        final Map<Integer, SoftReference<TimeSeriesData>> decoded = new HashMap<>();
        final Map<Integer, CompletableFuture<TimeSeriesData>> inFlight = new HashMap<>();

        Entry(File file, PixieFile records, long generation, Stamp stamp,
              List<PixieReader.SeriesInfo> series) {
            this.file = file;
            this.records = records;
            this.generation = generation;
            this.stamp = stamp;
            this.series = series;
        }
    }

    /**
     * The open files. Each is held weakly, so that the file's keys alone keep its entry.
     * A hold whose entry has gone is taken out at the next {@link #open}.
     */
    private final Map<File, WeakReference<Entry>> entries = new HashMap<>();

    /** Next generation; every reading of a file's records gets its own, store-wide. */
    private long nextGeneration = 1;

    /**
     * One decode at a time: a long series is tens of MB decoded, so concurrent decodes
     * would stack, and bounding peak memory is the point of the store. Daemon, so it
     * never keeps the IDE from exiting.
     */
    private final ExecutorService decoder = Executors.newSingleThreadExecutor(runnable -> {
        Thread thread = new Thread(runnable, "kalix-pixie-decode");
        thread.setDaemon(true);
        return thread;
    });

    /** Public for tests; the IDE uses {@link #shared()}. */
    public PixieStore() {
    }

    // --- whole-file memory check (issue #430) ---
    //
    // Shared by the views that decode every series of a file (the data viewer and the
    // FlowViz window), so a file is judged the same way wherever it is opened. Reads
    // the records only. A file over budget should be refused before decoding, pointing
    // the user at the Run Manager, which decodes only the series that are plotted.

    /**
     * Estimated peak bytes per point for a whole-file load: 17 held per point
     * (timestamp, value, validity flag) plus 8 for the view's own working
     * structures (the data viewer's union time index; plot headroom in FlowViz).
     */
    private static final long WHOLE_LOAD_BYTES_PER_POINT = 25;

    /**
     * Transient bytes per point of the series being decoded: the lz4s codec's regrouped
     * bytes before they become values (decoded arrays are adopted, not copied, by
     * TimeSeriesData).
     */
    private static final long DECODE_BYTES_PER_POINT = 8;

    /** Estimated peak memory to decode and hold every one of {@code series}. */
    public static long estimateWholeLoadBytes(List<PixieReader.SeriesInfo> series) {
        long totalPoints = 0;
        long longestSeries = 0;
        for (PixieReader.SeriesInfo info : series) {
            totalPoints += info.pointCount();
            longestSeries = Math.max(longestSeries, info.pointCount());
        }
        return estimateWholeLoadBytes(totalPoints, longestSeries);
    }

    /**
     * Estimated peak memory to decode and hold series totalling {@code totalPoints}
     * points, the longest of them {@code longestSeries} points, for callers that count
     * series that one file does not list together (the Run Manager's pool and pending fetches).
     */
    public static long estimateWholeLoadBytes(long totalPoints, long longestSeries) {
        return totalPoints * WHOLE_LOAD_BYTES_PER_POINT + longestSeries * DECODE_BYTES_PER_POINT;
    }

    /** The default whole-load budget: half the heap, leaving the rest to runs and other documents. */
    public static long defaultWholeLoadBudget() {
        return Runtime.getRuntime().maxMemory() / 2;
    }

    /** Sizes for refusal messages: one decimal of GB, or whole MB below that. */
    public static String formatBytes(long bytes) {
        double gb = bytes / (1024.0 * 1024 * 1024);
        return gb >= 1 ? String.format("%.1f GB", gb) : String.format("%,d MB", bytes / (1024 * 1024));
    }

    /**
     * Opens a Pixie file, walking only its records. Re-opening a file that is unchanged
     * on disk, while a key from the earlier opening is still held, returns the same keys
     * and keeps what has been decoded. A file that nobody holds a key to any more is read
     * again as a new opening. Re-opening one that
     * has changed reads the new records under a new generation and drops the old decoded
     * series. Keys from the old generation then fail as stale for every caller holding
     * them: a re-open by one window never silently hands another window different data.
     * Blocking (reads the file's records); call off the EDT.
     *
     * @return the file's series keys, in the order the file defines them
     * @throws IOException if the file is missing, is not a Pixie file, or cannot be read
     */
    public List<PixieSeriesKey> open(File pixieFile) throws IOException {
        if (PixieFormat.isOldPixieName(pixieFile.getName())) {
            throw new IOException(PixieFormat.oldPixieNotSupported(pixieFile.getName()));
        }
        File file = pixieFile.getCanonicalFile();
        if (!file.isFile()) {
            throw new IOException("Pixie file not found: " + file.getName());
        }

        synchronized (this) {
            forgetUnheld();
            Entry existing = current(file);
            if (existing != null && existing.stamp.equals(Stamp.of(file))) {
                return keysOf(existing);
            }
        }

        // Read outside the lock; stamp BEFORE reading so a rewrite that lands
        // mid-read fails the next stamp check instead of being trusted.
        Stamp stamp = Stamp.of(file);
        PixieFile records = PixieFile.open(file);
        if (records.incompleteBytes() > 0) {
            logger.warn("{} ends inside a record. Its last {} bytes are part of that record and are not read.",
                file, records.incompleteBytes());
        }
        List<PixieReader.SeriesInfo> series = List.copyOf(PixieReader.seriesInfo(records));
        synchronized (this) {
            // A concurrent open of the same bytes may have installed an entry while we
            // read. Reuse it: replacing it would start a new generation and make the
            // other caller's keys stale although nothing changed on disk.
            // If the file was rewritten while we read, a concurrent open may instead
            // hold the newer bytes. Ours are then the stale ones, and installing them
            // would replace a current entry with an old one.
            Entry concurrent = current(file);
            if (concurrent != null
                    && (concurrent.stamp.equals(stamp) || concurrent.stamp.equals(Stamp.of(file)))) {
                return keysOf(concurrent);
            }
            Entry entry = new Entry(file, records, nextGeneration++, stamp, series);
            entries.put(file, new WeakReference<>(entry));
            return keysOf(entry);
        }
    }

    /**
     * What the file says about a series: name, point count, time span, timestep.
     *
     * @throws IllegalArgumentException if the key is from an older generation of its file's
     *                                  records, or it has no such series
     */
    public synchronized PixieReader.SeriesInfo info(PixieSeriesKey key) {
        return seriesRow(key);
    }

    /**
     * The decoded series, from the cache if it is still there, otherwise decoded on
     * the store's background thread. Concurrent requests for one series share a
     * single decode. The future fails with {@link StaleFileException} if the file
     * changed since the key's {@link #open}, whether or not it has been re-opened since,
     * and with {@link IllegalArgumentException} if the file has no such series.
     */
    public CompletableFuture<TimeSeriesData> get(PixieSeriesKey key) {
        synchronized (this) {
            // A key whose records are not the file's current ones is from before the file
            // changed and was opened again. It is stale whether or not that later opening
            // is still held by anyone.
            Entry entry = key.entry();
            if (!isCurrent(entry)) {
                return CompletableFuture.failedFuture(new StaleFileException(key.file()));
            }
            PixieReader.SeriesInfo info;
            try {
                info = seriesRow(key);
            } catch (IllegalArgumentException e) {
                return CompletableFuture.failedFuture(e);
            }

            SoftReference<TimeSeriesData> cached = entry.decoded.get(key.index());
            TimeSeriesData data = cached != null ? cached.get() : null;
            if (data != null) {
                // A cached series is only as valid as the bytes it was decoded from.
                // Serve it only while the file is unchanged, as a decode would be.
                if (!entry.stamp.equals(currentStamp(entry))) {
                    return CompletableFuture.failedFuture(new StaleFileException(entry.file));
                }
                return CompletableFuture.completedFuture(data);
            }
            CompletableFuture<TimeSeriesData> pending = entry.inFlight.get(key.index());
            if (pending != null) {
                return pending;
            }

            CompletableFuture<TimeSeriesData> decode = new CompletableFuture<>();
            entry.inFlight.put(key.index(), decode);
            decoder.execute(() -> decodeInto(entry, info, decode));
            return decode;
        }
    }

    /**
     * {@link #get}, waited for: for worker threads that need a series before going on.
     * Never call on the EDT. Failures surface as thrown: an {@link IOException}
     * (including {@link StaleFileException}), a {@link RuntimeException}, or an
     * {@link Error} such as running out of memory.
     */
    public TimeSeriesData read(PixieSeriesKey key) throws IOException {
        try {
            return get(key).get();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new IOException("Interrupted while decoding", e);
        } catch (ExecutionException e) {
            Throwable cause = e.getCause();
            if (cause instanceof IOException io) {
                throw io;
            }
            if (cause instanceof RuntimeException runtime) {
                throw runtime;
            }
            if (cause instanceof Error error) {
                throw error;
            }
            throw new IOException(cause);
        }
    }

    /** Decode thread: check the stamp, decode, cache, settle the future. */
    private void decodeInto(Entry entry, PixieReader.SeriesInfo info, CompletableFuture<TimeSeriesData> decode) {
        try {
            if (!entry.stamp.equals(currentStamp(entry))) {
                throw new StaleFileException(entry.file);
            }
            TimeSeriesData data = PixieReader.readSeries(entry.records, info.index());
            synchronized (this) {
                // Caching into an entry that has since been replaced is harmless: only
                // keys from its own opening can reach it, and they fail as stale.
                entry.decoded.put(info.index(), new SoftReference<>(data));
                entry.inFlight.remove(info.index());
            }
            decode.complete(data);
        } catch (Throwable e) {
            // Every future must settle, errors included: a decode that runs out of memory
            // would otherwise leave its series "loading" forever, and the stuck in-flight
            // entry would hand the same unsettled future to every later request.
            synchronized (this) {
                entry.inFlight.remove(info.index());
            }
            decode.completeExceptionally(e);
        }
    }

    /**
     * Whether the store serves this file, for tests. It does while any key from the
     * file's latest opening is held.
     */
    boolean isOpen(File pixieFile) throws IOException {
        File file = pixieFile.getCanonicalFile();
        synchronized (this) {
            return current(file) != null;
        }
    }

    /** The number of files the store has a place for, for tests. Open files, and none that have gone. */
    synchronized int fileCount() {
        forgetUnheld();
        return entries.size();
    }

    // --- helpers (callers hold the lock where they touch entries) ---

    /** The file's stamp as it is on disk now, to compare with the one it was opened under. */
    private static Stamp currentStamp(Entry entry) {
        return Stamp.of(entry.file);
    }

    /** The open entry for a file, or null if it is not open or its keys have all been dropped. */
    private Entry current(File file) {
        WeakReference<Entry> held = entries.get(file);
        return held != null ? held.get() : null;
    }

    /** Whether {@code entry} is the one this store serves its file from. */
    private boolean isCurrent(Entry entry) {
        return current(entry.file) == entry;
    }

    /** Takes out of the map each hold whose entry has been collected. */
    private void forgetUnheld() {
        entries.values().removeIf(held -> held.get() == null);
    }

    /**
     * The key's own entry. A key holds it, so it is always there to be judged, where the
     * map may by now hold a later opening of the file or none.
     */
    private Entry entryFor(PixieSeriesKey key) {
        Entry entry = key.entry();
        if (!isCurrent(entry)) {
            throw new IllegalArgumentException("Key is from an older reading of " + key.file().getName()
                + "; the file has been re-opened since");
        }
        return entry;
    }

    private PixieReader.SeriesInfo seriesRow(PixieSeriesKey key) {
        List<PixieReader.SeriesInfo> series = entryFor(key).series;
        if (key.index() < 0 || key.index() >= series.size()) {
            throw new IllegalArgumentException("No series " + key.index() + " in " + key.file().getName());
        }
        return series.get(key.index());
    }

    private static List<PixieSeriesKey> keysOf(Entry entry) {
        List<PixieSeriesKey> keys = new ArrayList<>(entry.series.size());
        for (int index = 0; index < entry.series.size(); index++) {
            keys.add(new PixieSeriesKey(entry.file, entry.generation, index, entry));
        }
        return Collections.unmodifiableList(keys);
    }
}
