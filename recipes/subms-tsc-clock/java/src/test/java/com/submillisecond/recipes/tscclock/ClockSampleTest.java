package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

final class ClockSampleTest {

    @Test
    void midpointAndHalfWidthRoundAsInRust() {
        ClockSample even = new ClockSample(100, 0, 110);
        assertEquals(105L, even.mid());
        assertEquals(5L, even.halfWidth());
        ClockSample odd = new ClockSample(100, 0, 111);
        assertEquals(105L, odd.mid(), "floor");
        assertEquals(6L, odd.halfWidth(), "ceiling");
        ClockSample point = new ClockSample(7, 0, 7);
        assertEquals(7L, point.mid());
        assertEquals(0L, point.halfWidth());
    }
}
