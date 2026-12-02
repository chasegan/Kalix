package com.kalix.ide.linter.parsing;

import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** Every method that takes a key folds it. */
class FoldedKeyMapTest {

    private static FoldedKeyMap<Integer> map() {
        FoldedKeyMap<Integer> map = new FoldedKeyMap<>();
        map.put("Node.A", 1);
        map.put("kalix", 2);
        return map;
    }

    @Test
    void lookupsFoldTheKey() {
        FoldedKeyMap<Integer> map = map();
        assertEquals(1, map.get("NODE.a"));
        assertEquals(1, map.getOrDefault("node.A", 0));
        assertTrue(map.containsKey("Kalix"));
        assertTrue(map.keySet().contains("KALIX"));
        assertEquals(List.of("node.a", "kalix"), List.copyOf(map.keySet()));
    }

    @Test
    void aPutOnAnExistingKeyReplacesTheValueAndKeepsItsPlace() {
        FoldedKeyMap<Integer> map = map();
        map.put("NODE.A", 3);
        assertEquals(List.of("node.a", "kalix"), List.copyOf(map.keySet()));
        assertEquals(3, map.get("node.a"));
        assertEquals(3, map.putIfAbsent("node.A", 9));
        map.putAll(Map.of("KALIX", 4));
        assertEquals(2, map.size());
        assertEquals(4, map.get("kalix"));
    }

    @Test
    void computeMergeReplaceAndRemoveFoldTheKey() {
        FoldedKeyMap<Integer> map = map();
        assertEquals(1, map.computeIfAbsent("NODE.A", k -> 7));
        assertEquals(11, map.computeIfPresent("Node.a", (k, v) -> v + 10));
        assertEquals(12, map.compute("NODE.A", (k, v) -> v + 1));
        assertEquals(14, map.merge("Node.A", 2, Integer::sum));
        assertEquals(14, map.replace("NODE.A", 5));
        assertTrue(map.replace("node.A", 5, 6));
        assertFalse(map.remove("NODE.A", 5));
        assertTrue(map.remove("NODE.A", 6));
        assertTrue(map.keySet().remove("KALIX"));
        assertNull(map.remove("kalix"));
        assertTrue(map.isEmpty());
    }
}
