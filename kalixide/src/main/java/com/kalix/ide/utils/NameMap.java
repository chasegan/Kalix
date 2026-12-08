package com.kalix.ide.utils;

import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.BiConsumer;
import java.util.function.Function;

/**
 * Values keyed by {@link Name}, in insertion order: {@code get("Node.A")} finds what
 * was put under {@code node.a}.
 *
 * <p>This is deliberately not a {@link Map}. {@code Map.get} takes any object, so a
 * {@code Map<Name, V>} asked for a {@code String} compiles and finds nothing. Every
 * method here takes a {@code Name} or a spelling, and a spelling is folded on the way
 * in, so a lookup cannot miss by case.</p>
 *
 * <p>Putting a name already present replaces its value and keeps its first position
 * and its first spelling.</p>
 */
public final class NameMap<V> {

    private final Map<Name, V> entries = new LinkedHashMap<>();

    /** The value for the name, or {@code null}. */
    public V get(Name name) {
        return entries.get(name);
    }

    /** The value for the name this spells in any case, or {@code null}. */
    public V get(String spelling) {
        return spelling == null ? null : entries.get(Name.of(spelling));
    }

    public boolean contains(Name name) {
        return entries.containsKey(name);
    }

    /** Whether the name this spells, in any case, is present. */
    public boolean contains(String spelling) {
        return spelling != null && entries.containsKey(Name.of(spelling));
    }

    /** Sets the value for the name and returns the one it replaces, or {@code null}. */
    public V put(Name name, V value) {
        return entries.put(name, value);
    }

    /** Sets the value for the name unless it has one, and returns the one it has, or {@code null}. */
    public V putIfAbsent(Name name, V value) {
        return entries.putIfAbsent(name, value);
    }

    /** The value for the name, made by {@code mapping} and kept if it has none. */
    public V computeIfAbsent(Name name, Function<? super Name, ? extends V> mapping) {
        return entries.computeIfAbsent(name, mapping);
    }

    /** Removes the name and returns its value, or {@code null}. */
    public V remove(Name name) {
        return entries.remove(name);
    }

    public boolean isEmpty() {
        return entries.isEmpty();
    }

    public int size() {
        return entries.size();
    }

    /** The names, each in the spelling it was first put under, in insertion order. Read-only. */
    public Set<Name> names() {
        return Collections.unmodifiableSet(entries.keySet());
    }

    /** The values, in insertion order. Read-only. */
    public Collection<V> values() {
        return Collections.unmodifiableCollection(entries.values());
    }

    /** Each name and its value, in insertion order. */
    public void forEach(BiConsumer<? super Name, ? super V> action) {
        entries.forEach(action);
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof NameMap<?> map && entries.equals(map.entries);
    }

    @Override
    public int hashCode() {
        return entries.hashCode();
    }

    @Override
    public String toString() {
        return entries.toString();
    }
}
