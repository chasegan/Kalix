package com.kalix.ide.io.pixie;

import java.io.IOException;

/** The content of a file is not a valid Pixie file. Distinct from the filesystem refusing. */
public class PixieFormatException extends IOException {
    public PixieFormatException(String message) {
        super(message);
    }
}
