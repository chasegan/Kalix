package com.kalix.ide.runs;

import com.kalix.ide.document.ModelOrigin;

import java.io.File;

/**
 * What a run is launched with, captured on the event dispatch thread when the modeller
 * presses Run. A later tab switch cannot change any of it.
 *
 * @param origin           the model the run was launched from
 * @param modelText        the model's text at that moment
 * @param workingDirectory the folder the model's relative paths resolve against, or
 *                         {@code null} for an unsaved model
 */
public record RunRequest(ModelOrigin origin, String modelText, File workingDirectory) {
}
