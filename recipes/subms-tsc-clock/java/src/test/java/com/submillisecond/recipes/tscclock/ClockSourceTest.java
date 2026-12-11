package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

final class ClockSourceTest {

    @Test
    void namesMatchTheRustPort() {
        assertEquals("tsc", ClockSource.TSC.asStr());
        assertEquals("monotonic", ClockSource.MONOTONIC.asStr());
        assertEquals("nano_time", ClockSource.NANO_TIME.asStr());
        assertEquals(3, ClockSource.values().length);
    }
}
