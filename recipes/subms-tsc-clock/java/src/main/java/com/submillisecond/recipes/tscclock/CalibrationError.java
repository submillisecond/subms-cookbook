package com.submillisecond.recipes.tscclock;

/** Why a calibration was refused. Maps one to one onto the Rust enum. */
public enum CalibrationError {
    /** A sample's {@code ticksAfter} is below its {@code ticksBefore}. */
    BRACKET_INVERTED("bracket_inverted"),
    /** The reference clock did not advance between the two samples. */
    EMPTY_SPAN("empty_span"),
    /** The counter did not advance between the two samples. */
    TICKS_WENT_BACKWARDS("ticks_went_backwards"),
    /** The implied frequency is outside {@code [MIN_HZ, MAX_HZ]}. */
    FREQUENCY_OUT_OF_RANGE("frequency_out_of_range"),
    /** The error bound is above {@code MAX_ERROR_PPM}. */
    TOO_UNCERTAIN("too_uncertain");

    private final String name;

    CalibrationError(String name) {
        this.name = name;
    }

    /** Stable snake_case name, identical on both ports. */
    public String asStr() {
        return name;
    }
}
