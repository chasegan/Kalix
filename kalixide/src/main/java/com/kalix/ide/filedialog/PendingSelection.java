package com.kalix.ide.filedialog;

import java.util.List;

/**
 * A name a listing view has been asked to select, held until the listing shows it.
 *
 * <p>A listing arrives in batches, so the name may be asked for before the entry is there. The
 * request is kept from batch to batch and ends in one of four ways: the entry is found and
 * selected, the listing completes without it, the user selects something else, or the view
 * moves on. After any of them a later refilter selects nothing on its behalf.</p>
 *
 * <p>One per listing: the list view has one, and each column of the columns view has its
 * own. Used on the event dispatch thread only.</p>
 */
final class PendingSelection {

    /** Where the asked-for entry is, and whether the host is to be told it was selected. */
    record Found(int index, boolean reported) { }

    private String name;
    private boolean reported;
    private boolean listingComplete;

    /**
     * Asks for the entry called {@code name}, in place of any earlier request.
     *
     * @param reported whether the host is told when the entry is selected. A selection that
     *                 only draws the path the view was sent to is not reported.
     */
    void request(String name, boolean reported) {
        this.name = name;
        this.reported = reported;
    }

    /** Drops the request: the user selected something, or the view moved on. */
    void clear() {
        name = null;
        reported = false;
    }

    /** A new listing has begun. A request made before it is kept for it. */
    void listingStarted() {
        listingComplete = false;
    }

    /** The listing's last batch has been shown, so a name still asked for is not in it. */
    void listingCompleted() {
        listingComplete = true;
        clear();
    }

    /**
     * Looks for the asked-for entry among those now showing, and ends the request if it is
     * there or the listing is complete.
     *
     * @return where the entry is, or {@code null} when nothing is asked for or it is not
     *         showing
     */
    Found take(List<FsEntry> showing) {
        if (name == null) {
            return null;
        }
        Found found = null;
        for (int i = 0; i < showing.size() && found == null; i++) {
            if (showing.get(i).name().equals(name)) {
                found = new Found(i, reported);
            }
        }
        if (found != null || listingComplete) {
            clear();
        }
        return found;
    }
}
