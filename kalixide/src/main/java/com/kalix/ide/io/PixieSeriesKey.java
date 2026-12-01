package com.kalix.ide.io;

import java.io.File;

/**
 * Identity of one series in a Pixie file, as served by {@link PixieStore}: the canonical
 * {@code .pxy} file, the generation of the records it was read from, and the series' number
 * within it (from 0, in the order the file defines its series).
 *
 * <p>Deliberately not the series name. Names are file content and, once sanitised
 * for the Run Manager tree, a display label; per ADR-0003 §2.1 a label is never
 * the key. Callers map their own display refs to this key.
 *
 * <p>The generation pins the key to the records it came from. When a changed file is
 * re-opened, its records are re-read under a new generation, and keys from the old one
 * go stale rather than silently resolving to whatever series now has their number.
 *
 * @param file       canonical {@code .pxy} file
 * @param generation the store's generation of the records this key was read from
 * @param index      the series' number in the file
 */
public record PixieSeriesKey(File file, long generation, int index) {
}
