package com.kalix.ide.runs;

/** Run ids for tests that need distinct, recognisable ones. */
public final class TestRunIds {

    private TestRunIds() {
    }

    /** The id for test run {@code number}: the same number always gives an equal id. */
    public static RunId of(int number) {
        return new RunId(String.format("run%09d", number));
    }

    /** The number {@link #of} made {@code id} from. */
    public static int numberOf(RunId id) {
        return Integer.parseInt(id.uid().substring(3));
    }
}
