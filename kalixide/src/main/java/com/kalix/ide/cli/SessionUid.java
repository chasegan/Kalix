package com.kalix.ide.cli;

import java.security.SecureRandom;
import java.util.Base64;

/**
 * The uid of an engine session, which is also the id of the run or optimisation the
 * session carries (ADR-0037 §2). The IDE generates it and starts the engine with
 * {@code kalix new-session --uid <uid>}, so the id exists before the process does.
 *
 * <p>The form is the engine's own (its {@code Session::generate_session_id}): 9 random
 * bytes as unpadded base64url, which is 12 characters. The engine refuses any other.</p>
 */
public final class SessionUid {

    /** The length of a uid in characters. */
    public static final int LENGTH = 12;

    private static final int RANDOM_BYTES = 9;
    private static final SecureRandom RANDOM = new SecureRandom();

    private SessionUid() {
    }

    /** A new uid. */
    public static String generate() {
        byte[] bytes = new byte[RANDOM_BYTES];
        RANDOM.nextBytes(bytes);
        return Base64.getUrlEncoder().withoutPadding().encodeToString(bytes);
    }

    /** Whether {@code uid} has the form of a generated one. */
    public static boolean isValid(String uid) {
        if (uid == null || uid.length() != LENGTH) {
            return false;
        }
        for (int i = 0; i < uid.length(); i++) {
            char c = uid.charAt(i);
            boolean ok = (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')
                || (c >= '0' && c <= '9') || c == '-' || c == '_';
            if (!ok) {
                return false;
            }
        }
        return true;
    }
}
