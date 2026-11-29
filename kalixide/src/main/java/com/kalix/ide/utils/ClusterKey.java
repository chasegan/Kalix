package com.kalix.ide.utils;

import java.util.Objects;

/**
 * The identity of a cluster: its name folded as node names are (ADR-0010 §6.2;
 * {@link EngineNames#nodeKey}), so {@code Teemburra} and {@code teemburra} make one key.
 * Every map of clusters is keyed by this, never by a spelling, which stays a {@code String}
 * and is what is shown (ADR-0003 §2.1, §2.4).
 */
public record ClusterKey(String value) {

    public ClusterKey {
        value = EngineNames.nodeKey(Objects.requireNonNull(value, "cluster name"));
    }
}
