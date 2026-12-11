package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

final class TscFeaturesTest {

    @Test
    void leaf15FrequencyIsCrystalTimesRatio() {
        assertEquals(4_185_600_000L, TscFeatures.tscHzFromLeaf15(2, 218, 38_400_000));
        assertEquals(3_000_000_000L, TscFeatures.tscHzFromLeaf15(2, 250, 24_000_000));
    }

    @Test
    void leaf15ZeroMeansNotEnumerated() {
        assertEquals(0L, TscFeatures.tscHzFromLeaf15(0, 218, 38_400_000));
        assertEquals(0L, TscFeatures.tscHzFromLeaf15(2, 0, 38_400_000));
        assertEquals(0L, TscFeatures.tscHzFromLeaf15(2, 218, 0));
    }

    @Test
    void leaf15ReadsRegistersAsUnsigned() {
        // 0xFFFFFFFF crystal at 0xFFFFFFFF / 0xFFFFFFFF is the crystal itself.
        assertEquals(0xFFFF_FFFFL, TscFeatures.tscHzFromLeaf15(-1, -1, -1));
    }

    @Test
    void detectIsNoneOnTheJvm() {
        assertEquals(TscFeatures.none(), TscFeatures.detect());
        assertFalse(TscFeatures.detect().usable());
    }

    @Test
    void usableNeedsBothCounterAndInvariance() {
        assertFalse(new TscFeatures(true, true, false, false, 0).usable());
        assertFalse(new TscFeatures(false, false, true, false, 0).usable());
        assertTrue(new TscFeatures(true, false, true, true, 0).usable());
    }
}
