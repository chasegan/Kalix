package com.kalix.ide.filedialog;

import org.junit.jupiter.api.Test;

import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/** Verifies {@link PendingSelection}: how long a request is kept, and each way it ends. */
class PendingSelectionTest {

    private static final List<FsEntry> FIRST_BATCH = List.of(entry("a"), entry("b"));
    private static final List<FsEntry> SECOND_BATCH = List.of(entry("a"), entry("b"), entry("c"));

    private final PendingSelection pending = new PendingSelection();

    private static FsEntry entry(String name) {
        return new FsEntry(Path.of("dir", name), name, false, 0, 0);
    }

    @Test
    void nothingAskedForFindsNothing() {
        assertNull(pending.take(FIRST_BATCH));
    }

    @Test
    void aRequestIsKeptUntilTheBatchThatHoldsIt() {
        pending.request("c", true);
        assertNull(pending.take(List.of()));
        assertNull(pending.take(FIRST_BATCH));
        assertEquals(new PendingSelection.Found(2, true), pending.take(SECOND_BATCH));
    }

    @Test
    void aFoundRequestIsNotFoundAgain() {
        pending.request("a", true);
        pending.take(FIRST_BATCH);
        assertNull(pending.take(FIRST_BATCH));
    }

    @Test
    void aRequestEndsWhenTheListingCompletesWithoutIt() {
        pending.request("c", true);
        pending.take(FIRST_BATCH);
        pending.listingCompleted();
        assertNull(pending.take(SECOND_BATCH), "a later refilter that shows it selects nothing");
    }

    @Test
    void aRequestForANameNotInACompleteListingEndsAtOnce() {
        pending.listingCompleted();
        pending.request("c", true);
        assertNull(pending.take(FIRST_BATCH));
        assertNull(pending.take(SECOND_BATCH));
    }

    @Test
    void aRequestMadeBeforeAReloadIsKeptForIt() {
        pending.listingCompleted();
        pending.request("c", false);
        pending.listingStarted();
        assertNull(pending.take(FIRST_BATCH));
        assertEquals(new PendingSelection.Found(2, false), pending.take(SECOND_BATCH));
    }

    @Test
    void clearingEndsTheRequest() {
        pending.request("c", true);
        pending.clear();
        assertNull(pending.take(SECOND_BATCH));
    }

    @Test
    void aLaterRequestDoesNotInheritAnEarlierOnesReporting() {
        pending.request("x", true);
        pending.listingCompleted();
        pending.listingStarted();
        pending.request("a", false);
        assertEquals(new PendingSelection.Found(0, false), pending.take(FIRST_BATCH));
    }
}
