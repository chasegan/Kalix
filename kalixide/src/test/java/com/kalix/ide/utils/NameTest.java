package com.kalix.ide.utils;

import org.junit.jupiter.api.Test;

import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** A name is matched ignoring case and keeps its spelling (ADR-0031 §4). */
class NameTest {

    @Test
    void spellingsThatDifferOnlyInCaseAreOneName() {
        assertEquals(Name.of("Teemburra_Dam"), Name.of("teemburra_dam"));
        assertEquals(Name.of("Teemburra_Dam").hashCode(), Name.of("TEEMBURRA_DAM").hashCode());
        assertNotEquals(Name.of("dam"), Name.of("dam_2"));

        Set<Name> names = new HashSet<>(List.of(Name.of("Dam")));
        assertTrue(names.contains(Name.of("DAM")));
        assertFalse(names.add(Name.of("dam")));
    }

    @Test
    void theSpellingIsKeptForDisplayAndTheFoldedFormForKalixsOwnWords() {
        Name name = Name.of("Node.Weir");
        assertEquals("Node.Weir", name.written());
        assertEquals("Node.Weir", name.toString());
        assertEquals("Node.Weir", "" + name);
        assertEquals("node.weir", name.folded());
        assertTrue(Name.of("Type").is("type"));
        assertTrue(Name.of("type").is("TYPE"));
        assertFalse(Name.of("type").is("types"));
        assertFalse(Name.of("type").is(null));
    }

    @Test
    void theFoldIsAsciiOnlyAsTheEnginesIs() {
        assertEquals("abc_xyz09", Name.fold("ABC_xyz09"));
        // The Kelvin sign lowercases to k in Unicode; the engine's ASCII fold leaves it.
        assertEquals("K", Name.fold("K"));
        assertNotEquals(Name.of("K"), Name.of("k"));
        String lower = "already_lower";
        assertSame(lower, Name.fold(lower));
    }

    @Test
    void theFoldDoesNotFollowTheDefaultLocale() {
        Locale saved = Locale.getDefault();
        try {
            Locale.setDefault(Locale.forLanguageTag("tr-TR"));
            assertEquals("inflow", Name.fold("INFLOW"));
            assertEquals(Name.of("I"), Name.of("i"));
        } finally {
            Locale.setDefault(saved);
        }
    }

    @Test
    void aMapFindsANameInAnyCaseAndKeepsItsFirstSpellingAndPlace() {
        NameMap<Integer> map = new NameMap<>();
        map.put(Name.of("Node.A"), 1);
        map.put(Name.of("kalix"), 2);

        assertEquals(1, map.get("NODE.a"));
        assertEquals(1, map.get(Name.of("node.A")));
        assertTrue(map.contains("Kalix"));
        assertTrue(map.contains(Name.of("KALIX")));
        assertNull(map.get("outputs"));
        assertNull(map.get((String) null));
        assertFalse(map.contains((String) null));

        assertEquals(1, map.put(Name.of("NODE.A"), 3));
        assertEquals(3, map.get("node.a"));
        assertEquals(3, map.putIfAbsent(Name.of("node.a"), 9));
        assertEquals(2, map.size());
        assertEquals(List.of("Node.A", "kalix"), map.names().stream().map(Name::written).toList());
        assertEquals(List.of(3, 2), List.copyOf(map.values()));

        assertEquals(3, map.remove(Name.of("Node.a")));
        assertFalse(map.contains("node.a"));
        assertEquals(7, map.computeIfAbsent(Name.of("Fn"), name -> 7));
        assertEquals(7, map.get("fn"));
    }
}
