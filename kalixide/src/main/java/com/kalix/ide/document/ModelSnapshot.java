package com.kalix.ide.document;

/**
 * A model's text at one moment, with the name to show for it.
 *
 * @param label the model's name as the modeller reads it
 * @param text  the model's text
 */
public record ModelSnapshot(String label, String text) {
}
