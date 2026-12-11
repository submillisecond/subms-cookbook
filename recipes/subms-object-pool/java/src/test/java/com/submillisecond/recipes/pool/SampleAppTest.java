package com.submillisecond.recipes.pool;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;

import org.junit.jupiter.api.Test;

/** Pins the behaviour each section of {@link SampleApp} demonstrates. */
final class SampleAppTest {

    @Test
    void quickstart() {
        // quickstart:begin
        ObjectPool<byte[]> pool = new ObjectPool<>(4, () -> new byte[64]);
        long t = pool.acquire();                       // ObjectPool.EXHAUSTED when empty
        pool.get(t)[0] = 0x42;
        assertEquals(0, ObjectPool.index(t));
        pool.release(t);                               // slot 0 is free again
        long u = pool.acquire();
        assertEquals(0x42, pool.get(u)[0]);            // and comes back as it was left
        pool.release(u);
        // quickstart:end
    }

    @Test
    void baseDecoderToRiskMatchesTheClosedForm() throws InterruptedException {
        PrintStream orig = System.out;
        long notional;
        try {
            System.setOut(new PrintStream(new ByteArrayOutputStream(), true, StandardCharsets.UTF_8));
            notional = SampleApp.decoderToRisk(new ObjectPool<>(64, SampleApp.Order::new));
        } finally {
            System.setOut(orig);
        }
        long expected = 0;
        for (long id = 0; id < 100_000; id++) {
            expected += (10_000 + id % 50) * (1 + id % 9) * (id % 2 == 0 ? 1 : -1);
        }
        assertEquals(expected, notional);
    }

    @Test
    void mainPrintsTheSameLinesAsTheRustSampleApp() throws InterruptedException {
        PrintStream orig = System.out;
        ByteArrayOutputStream a = new ByteArrayOutputStream();
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        try {
            System.setOut(new PrintStream(a, true, StandardCharsets.UTF_8));
            SampleApp.main(new String[0]);
            System.setOut(new PrintStream(b, true, StandardCharsets.UTF_8));
            SampleApp.main(new String[0]);
        } finally {
            System.setOut(orig);
        }
        String out = a.toString(StandardCharsets.UTF_8);
        assertEquals(out, b.toString(StandardCharsets.UTF_8));
        assertTrue(out.contains("orders checked: 100000"));
        assertTrue(out.contains("net notional in ticks: -209684"));
        assertTrue(out.contains("every slot home afterwards: true"));
        assertTrue(out.contains("next acquire: None, so reject the order upstream"));
        assertTrue(out.contains("round trips: 10000, slots parked in the magazine: 8"));
        assertTrue(out.contains("slots still on the shared list: 248"));
        assertTrue(out.contains("after the cache drops: 256"));
        assertTrue(out.contains("acquired 4, released 4, exhausted 4, outstanding 0, high water 4"));
    }
}
