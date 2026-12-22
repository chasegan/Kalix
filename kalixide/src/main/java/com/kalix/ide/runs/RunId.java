package com.kalix.ide.runs;

import com.kalix.ide.cli.SessionUid;

/**
 * The identity of a run (ADR-0037 §2): the uid of its engine session, generated when the
 * modeller presses Run and given to the engine at start-up. It is the same string in the
 * IDE, in the session log and in the engine's messages, and it never changes. A run's
 * name is a separate label (ADR-0003 §1).
 *
 * @param uid the session uid, in the engine's form
 */
public record RunId(String uid) {

    public RunId {
        if (!SessionUid.isValid(uid)) {
            throw new IllegalArgumentException("Not a run id: " + uid);
        }
    }

    /** A new id. */
    public static RunId generate() {
        return new RunId(SessionUid.generate());
    }

    @Override
    public String toString() {
        return uid;
    }
}
