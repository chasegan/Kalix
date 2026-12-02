package com.kalix.ide.linter.parsing;

import java.util.AbstractSet;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.BiFunction;
import java.util.function.Function;

/**
 * A map keyed by {@link IniSyntax#fold folded} names, in insertion order: every
 * method that takes a key folds it, so {@code get("Node.A")} finds {@code node.a}.
 * Section headers, keys and node names are matched ignoring case, as the engine
 * matches them; the written spelling lives on the value. The key set holds the
 * folded keys and answers {@code contains} and {@code remove} folded too.
 *
 * <p>A put for a key already present replaces the value and keeps the key's first
 * position, as {@link LinkedHashMap} does; unlike {@code ModelParser}, which moves a
 * node defined again to the end.</p>
 */
public class FoldedKeyMap<V> extends LinkedHashMap<String, V> {

    private static Object fold(Object key) {
        return key instanceof String name ? IniSyntax.fold(name) : key;
    }

    @Override
    public V get(Object key) {
        return super.get(fold(key));
    }

    @Override
    public V getOrDefault(Object key, V defaultValue) {
        return super.getOrDefault(fold(key), defaultValue);
    }

    @Override
    public boolean containsKey(Object key) {
        return super.containsKey(fold(key));
    }

    @Override
    public V put(String key, V value) {
        return super.put(IniSyntax.fold(key), value);
    }

    @Override
    public V putIfAbsent(String key, V value) {
        return super.putIfAbsent(IniSyntax.fold(key), value);
    }

    @Override
    public void putAll(Map<? extends String, ? extends V> other) {
        other.forEach(this::put);
    }

    @Override
    public V computeIfAbsent(String key, Function<? super String, ? extends V> mapping) {
        return super.computeIfAbsent(IniSyntax.fold(key), mapping);
    }

    @Override
    public V computeIfPresent(String key, BiFunction<? super String, ? super V, ? extends V> remapping) {
        return super.computeIfPresent(IniSyntax.fold(key), remapping);
    }

    @Override
    public V compute(String key, BiFunction<? super String, ? super V, ? extends V> remapping) {
        return super.compute(IniSyntax.fold(key), remapping);
    }

    @Override
    public V merge(String key, V value, BiFunction<? super V, ? super V, ? extends V> remapping) {
        return super.merge(IniSyntax.fold(key), value, remapping);
    }

    @Override
    public V replace(String key, V value) {
        return super.replace(IniSyntax.fold(key), value);
    }

    @Override
    public boolean replace(String key, V oldValue, V newValue) {
        return super.replace(IniSyntax.fold(key), oldValue, newValue);
    }

    @Override
    public V remove(Object key) {
        return super.remove(fold(key));
    }

    @Override
    public boolean remove(Object key, Object value) {
        return super.remove(fold(key), value);
    }

    @Override
    public Set<String> keySet() {
        Set<String> keys = super.keySet();
        return new AbstractSet<>() {
            @Override
            public Iterator<String> iterator() {
                return keys.iterator();
            }

            @Override
            public int size() {
                return keys.size();
            }

            @Override
            public boolean contains(Object key) {
                return keys.contains(fold(key));
            }

            @Override
            public boolean remove(Object key) {
                return keys.remove(fold(key));
            }
        };
    }
}
