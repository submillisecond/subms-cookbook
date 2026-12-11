package com.submillisecond.recipes.tscclock;

/** Thrown where the Rust port returns {@code Err(CalibrationError)}. */
public final class CalibrationException extends Exception {
    private static final long serialVersionUID = 1L;

    private final CalibrationError error;

    CalibrationException(CalibrationError error) {
        super(error.asStr());
        this.error = error;
    }

    /** The reason, as the Rust port names it. */
    public CalibrationError error() {
        return error;
    }
}
