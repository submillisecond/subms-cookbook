package com.submillisecond.recipes.tscclock;

/**
 * What CPUID says about the counter. The JVM cannot execute CPUID, so
 * {@link #detect()} always returns {@link #none()}; the record exists so a
 * value read by native code can be carried and checked on the Java side.
 *
 * @param hasTsc CPUID 01H EDX bit 4: the counter exists
 * @param hasRdtscp CPUID 80000001H EDX bit 27: {@code RDTSCP} exists
 * @param invariant CPUID 80000007H EDX bit 8: constant rate in every P-, C- and T-state
 * @param hypervisor CPUID 01H ECX bit 31: running under a hypervisor
 * @param cpuidHz TSC frequency from CPUID 15H, or 0 when not enumerated
 */
public record TscFeatures(boolean hasTsc, boolean hasRdtscp, boolean invariant, boolean hypervisor, long cpuidHz) {

    private static final TscFeatures NONE = new TscFeatures(false, false, false, false, 0L);

    /** Every bit false and no frequency. */
    public static TscFeatures none() {
        return NONE;
    }

    /** Always {@link #none()}: there is no CPUID on the stock JDK. */
    public static TscFeatures detect() {
        return NONE;
    }

    /** The counter exists and is invariant, so it can back a clock. */
    public boolean usable() {
        return hasTsc && invariant;
    }

    /**
     * TSC frequency from CPUID 15H registers, read as unsigned 32-bit values:
     * {@code crystalHz * numerator / denominator}, or 0 when any is 0.
     */
    public static long tscHzFromLeaf15(int denominator, int numerator, int crystalHz) {
        if (denominator == 0 || numerator == 0 || crystalHz == 0) {
            return 0L;
        }
        // Two unsigned 32-bit values multiply into an unsigned 64-bit product,
        // which a signed long holds bit for bit; the division must be unsigned.
        long product = Integer.toUnsignedLong(crystalHz) * Integer.toUnsignedLong(numerator);
        return Long.divideUnsigned(product, Integer.toUnsignedLong(denominator));
    }
}
