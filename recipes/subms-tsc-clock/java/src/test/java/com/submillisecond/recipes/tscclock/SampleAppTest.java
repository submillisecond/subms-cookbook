package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;

import org.junit.jupiter.api.Test;

/** Pins the offline section, which the Rust sample app prints byte for byte. */
final class SampleAppTest {

    private static final String OFFLINE = String.join("\n",
        "== offline: a capture stamped in ticks ==",
        "calibration {\"hz\":3000000000,\"mult\":1431655765,\"shift\":32,\"error_ppm\":2,\"span_ns\":0}",
        "     wire_in -> decoded        1350 ticks    449 ns",
        "     decoded -> risk_checked   1560 ticks    519 ns",
        "risk_checked -> order_out      1290 ticks    429 ns",
        "wire to wire 4200 ticks 1399 ns, +/- 1 ns",
        "");

    private static String capture(boolean live) throws Exception {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        PrintStream out = new PrintStream(bytes, true, StandardCharsets.UTF_8);
        if (live) {
            SampleApp.liveHops(out);
        } else {
            SampleApp.offlineCapture(out);
        }
        return bytes.toString(StandardCharsets.UTF_8).replace("\r\n", "\n");
    }

    @Test
    void offlineCaptureMatchesTheRustOutput() throws Exception {
        assertEquals(OFFLINE, capture(false));
    }

    @Test
    void liveSectionSaysItIsNanoTime() throws Exception {
        String out = capture(true);
        assertTrue(out.contains("source nano_time mode lfence invariant false hypervisor false cpuid_hz 0"), out);
        assertTrue(out.contains("calibration {\"hz\":1000000000,\"mult\":4294967296"), out);
        assertTrue(out.contains("  decode ") && out.contains("    risk ") && out.contains("  encode "), out);
    }
}
