package com.kalix.ide.cli;

import org.junit.jupiter.api.Test;

import java.util.HashSet;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * The IDE generates session uids in the engine's form (ADR-0037 §2). The engine's own
 * check is {@code Session::is_valid_session_id} in {@code src/apis/stdio/session.rs},
 * and its tests refuse the same strings these do.
 */
class SessionUidTest {

    @Test
    void aGeneratedUidHasTheEnginesForm() {
        Set<String> seen = new HashSet<>();
        for (int i = 0; i < 1000; i++) {
            String uid = SessionUid.generate();
            assertEquals(SessionUid.LENGTH, uid.length(), uid);
            assertTrue(SessionUid.isValid(uid), uid);
            assertTrue(seen.add(uid), "repeated uid " + uid);
        }
    }

    @Test
    void aUidOfAnotherFormIsNotValid() {
        assertTrue(SessionUid.isValid("q3Zx-8Lk_a2B"));
        for (String bad : new String[] {"", "short", "q3Zx-8Lk_a2Bx", "q3Zx-8Lk_a2=",
                "q3Zx 8Lk_a2B", "q3Zx/8Lk+a2B", "q3Zx-8Lk_a2é", "session-3"}) {
            assertFalse(SessionUid.isValid(bad), bad);
        }
        assertFalse(SessionUid.isValid(null));
    }
}
