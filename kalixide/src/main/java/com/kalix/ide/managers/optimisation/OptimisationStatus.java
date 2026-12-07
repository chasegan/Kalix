package com.kalix.ide.managers.optimisation;

import com.kalix.ide.themes.StatusColors;

import java.awt.Color;

/**
 * Enum representing the status of an optimisation run.
 * Provides display-friendly names for UI presentation.
 */
public enum OptimisationStatus {
    CONFIGURING("Configuring"),
    STARTING("Starting"),
    LOADING("Loading Model"),
    RUNNING("Optimising"),
    DONE("Complete"),
    ERROR("Failed"),
    STOPPED("Stopped");

    private final String displayName;

    OptimisationStatus(String displayName) {
        this.displayName = displayName;
    }

    public String getDisplayName() {
        return displayName;
    }

    @Override
    public String toString() {
        return displayName;
    }

    /**
     * The text colour for this status in the current theme, read on each call: the colours
     * the session and run trees share ({@link StatusColors}).
     *
     * @return A color appropriate for this status
     */
    public Color getStatusColor() {
        switch (this) {
            case DONE:
                return StatusColors.green();
            case RUNNING:
            case LOADING:
                return StatusColors.blue();
            case ERROR:
                return StatusColors.red();
            case STARTING:
            case CONFIGURING:
                return StatusColors.yellow();
            case STOPPED:
                return StatusColors.muted();
            default:
                return StatusColors.plain();
        }
    }
}