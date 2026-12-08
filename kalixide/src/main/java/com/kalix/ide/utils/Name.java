package com.kalix.ide.utils;

import java.util.Objects;

/**
 * A name in a model file: a section header, a key, or a name the modeller defines
 * (a node, a table, a constant, an input alias). It is matched ignoring case, as the
 * engine matches it, so {@code Dam} and {@code dam} are equal and hash alike
 * (ADR-0031 §4). The spelling that was written is kept for display and for edits
 * (ADR-0003 §2.1), and plays no part in equality.
 *
 * <p>Anything that compares two names, or keys a map or a set by one, holds a
 * {@code Name} and never a {@code String}, so that a comparison cannot forget to
 * fold. {@link NameMap} is the map; a set is a {@code Set<Name>}.</p>
 *
 * <p>This is the one place the IDE folds a name. The fold is ASCII only, as the
 * engine's is, and does not depend on the default locale.</p>
 */
public final class Name {

    private final String written;
    private final String key;

    private Name(String written) {
        this.written = Objects.requireNonNull(written, "name");
        this.key = fold(written);
    }

    /** The name with this spelling. */
    public static Name of(String written) {
        return new Name(written);
    }

    /** The spelling as written: what to show, and what to write back to the file. */
    public String written() {
        return written;
    }

    /**
     * The name as the engine stores it, in lowercase. Use it to compare against
     * Kalix's own lowercase words ({@code switch (key.folded())}) and to build
     * engine-facing text; to compare two names, compare the {@code Name}s.
     */
    public String folded() {
        return key;
    }

    /**
     * Whether this is the name {@code other} spells, in any case. This is for one of
     * Kalix's own words ({@code key.is("type")}); two names from a model are compared
     * as {@code Name}s.
     */
    public boolean is(String other) {
        return other != null && key.equals(fold(other));
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Name name && key.equals(name.key);
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    /** The spelling as written, so a name put into a message reads as the modeller wrote it. */
    @Override
    public String toString() {
        return written;
    }

    /**
     * Text lowercased in ASCII only, as the engine folds section headers, keys and
     * names. Returns the same string when it has no capitals.
     */
    public static String fold(String text) {
        int i = 0;
        int length = text.length();
        while (i < length && !isAsciiUpper(text.charAt(i))) {
            i++;
        }
        if (i == length) {
            return text;
        }
        char[] chars = text.toCharArray();
        for (; i < length; i++) {
            if (isAsciiUpper(chars[i])) {
                chars[i] = (char) (chars[i] + ('a' - 'A'));
            }
        }
        return new String(chars);
    }

    private static boolean isAsciiUpper(char c) {
        return c >= 'A' && c <= 'Z';
    }
}
