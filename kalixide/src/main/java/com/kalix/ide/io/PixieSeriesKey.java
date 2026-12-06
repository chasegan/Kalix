package com.kalix.ide.io;

import java.io.File;
import java.util.Objects;

/**
 * Identity of one series in a Pixie file, as served by {@link PixieStore}: the canonical
 * {@code .pxy} file, the generation of the records it was read from, and the series' number
 * within it (from 0, in the order the file defines its series). Two keys are equal when
 * these three are.
 *
 * <p>Deliberately not the series name. Names are file content and, once sanitised
 * for the Run Manager tree, a display label; per ADR-0003 §2.1 a label is never
 * the key. Callers map their own display refs to this key.
 *
 * <p>The generation pins the key to the records it came from. When a changed file is
 * re-opened, its records are re-read under a new generation, and keys from the old one
 * go stale rather than silently resolving to whatever series now has their number.
 *
 * <p>A key is also what keeps its file open. The store holds a file's records for as long
 * as any key from that opening is held, and lets them go when none is. So a caller that
 * will ask for a series later keeps its key, and a caller that is done with a file drops
 * its keys. There is nothing to close.
 */
public final class PixieSeriesKey {

    private final File file;
    private final long generation;
    private final int index;

    /** The store's entry for the opening this key is from. Held here so that the store keeps it (see the class note). */
    private final PixieStore.Entry entry;

    /** Keys come from {@link PixieStore#open}. */
    PixieSeriesKey(File file, long generation, int index, PixieStore.Entry entry) {
        this.file = file;
        this.generation = generation;
        this.index = index;
        this.entry = Objects.requireNonNull(entry);
    }

    /** The canonical {@code .pxy} file. */
    public File file() {
        return file;
    }

    /** The store's generation of the records this key was read from. */
    public long generation() {
        return generation;
    }

    /** The series' number in the file. */
    public int index() {
        return index;
    }

    /** The store's entry for the opening this key is from. */
    PixieStore.Entry entry() {
        return entry;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof PixieSeriesKey key
            && generation == key.generation && index == key.index && file.equals(key.file);
    }

    @Override
    public int hashCode() {
        return Objects.hash(file, generation, index);
    }

    @Override
    public String toString() {
        return "PixieSeriesKey[file=" + file + ", generation=" + generation + ", index=" + index + "]";
    }
}
