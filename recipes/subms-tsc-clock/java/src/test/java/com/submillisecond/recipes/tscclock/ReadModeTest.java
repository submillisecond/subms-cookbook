package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

final class ReadModeTest {

    @Test
    void namesMatchTheRustPort() {
        assertEquals("plain", ReadMode.PLAIN.asStr());
        assertEquals("lfence", ReadMode.LFENCE.asStr());
        assertEquals("rdtscp", ReadMode.RDTSCP.asStr());
        assertEquals(3, ReadMode.values().length);
    }
}
