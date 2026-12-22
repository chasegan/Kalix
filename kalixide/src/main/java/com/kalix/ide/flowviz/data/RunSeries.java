package com.kalix.ide.flowviz.data;

import com.kalix.ide.runs.RunId;

/**
 * {@link SeriesRef} variant for a series produced by a specific simulation run.
 *
 * <p>{@code runId} is the run's id, assigned when the run is launched (ADR-0037 §2)
 * and never mutates — renaming a run does not change it. This makes the identity
 * invariant across UI relabelling, which is the whole point of the {@code SeriesRef}
 * abstraction.</p>
 *
 * <p>{@code (runId, baseName)} is unique because a run produces a fixed set of distinct
 * output series.</p>
 */
public record RunSeries(RunId runId, String baseName) implements SeriesRef {
}
