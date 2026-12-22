package com.kalix.ide.managers;

import javax.swing.tree.DefaultMutableTreeNode;
import java.util.HashMap;
import java.util.Map;

/**
 * Session-keyed tree bookkeeping for the optimisation window, which tracks CLI sessions
 * in a {@code JTree}: sessionKey → tree node and last-seen status. A dumb, EDT-confined
 * holder whose single {@link #remove} clears both maps for a key, so a partial removal
 * cannot leak.
 *
 * <p>The Run Manager used this too until its runs moved to {@code RunRegistry}
 * (ADR-0037), where a run's name and state live on the run. The Optimiser follows when
 * optimisations join the registry, and this class goes with it.</p>
 *
 * @param <S> the window's status enum (e.g. {@code OptimisationStatus})
 */
public final class SessionTreeBookkeeping<S> {

    private final Map<String, DefaultMutableTreeNode> sessionToNode = new HashMap<>();
    private final Map<String, S> lastKnownStatus = new HashMap<>();

    /** Registers (or replaces) the tree node displayed for a session. */
    public void putNode(String sessionKey, DefaultMutableTreeNode node) {
        sessionToNode.put(sessionKey, node);
    }

    /** The tree node displayed for a session, or {@code null} if untracked. */
    public DefaultMutableTreeNode node(String sessionKey) {
        return sessionToNode.get(sessionKey);
    }

    /** Records the last-seen status for a session. */
    public void putStatus(String sessionKey, S status) {
        lastKnownStatus.put(sessionKey, status);
    }

    /** The last-seen status for a session, or {@code null}. */
    public S status(String sessionKey) {
        return lastKnownStatus.get(sessionKey);
    }

    /**
     * Removes every trace of a session, node and status, in one operation, returning the
     * removed tree node (or {@code null}).
     */
    public DefaultMutableTreeNode remove(String sessionKey) {
        lastKnownStatus.remove(sessionKey);
        return sessionToNode.remove(sessionKey);
    }
}
