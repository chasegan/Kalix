package com.kalix.ide.io.pixie;

import java.io.IOException;

/**
 * The content of a Pixie file, or of one of its blocks, is not valid. Distinct from the
 * filesystem refusing, which is a plain {@link IOException}.
 */
public class PixieFormatException extends IOException {
    public PixieFormatException(String message) {
        super(message);
    }
}
