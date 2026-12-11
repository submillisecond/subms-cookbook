use super::*;

#[test]
fn leaf15_frequency_is_crystal_times_ratio() {
    // The dev box: a 38.4 MHz crystal at 218/2.
    assert_eq!(tsc_hz_from_leaf15(2, 218, 38_400_000), 4_185_600_000);
    // A 24 MHz crystal at 250/2, a common client part.
    assert_eq!(tsc_hz_from_leaf15(2, 250, 24_000_000), 3_000_000_000);
}

#[test]
fn leaf15_zero_means_not_enumerated() {
    assert_eq!(tsc_hz_from_leaf15(0, 218, 38_400_000), 0);
    assert_eq!(tsc_hz_from_leaf15(2, 0, 38_400_000), 0);
    assert_eq!(tsc_hz_from_leaf15(2, 218, 0), 0);
}

#[test]
fn none_is_unusable() {
    let f = TscFeatures::none();
    assert!(!f.usable());
    assert_eq!(f.cpuid_hz, 0);
}

#[test]
fn usable_needs_both_counter_and_invariance() {
    let base = TscFeatures::none();
    let only_tsc = TscFeatures {
        has_tsc: true,
        ..base
    };
    let only_inv = TscFeatures {
        invariant: true,
        ..base
    };
    let both = TscFeatures {
        has_tsc: true,
        invariant: true,
        ..base
    };
    assert!(!only_tsc.usable());
    assert!(!only_inv.usable());
    assert!(both.usable());
}

#[test]
fn detect_is_stable_across_calls() {
    let a = TscFeatures::detect();
    assert_eq!(a, TscFeatures::detect());
    #[cfg(target_arch = "x86_64")]
    assert!(a.has_tsc, "every x86_64 CPU has the counter");
    #[cfg(not(target_arch = "x86_64"))]
    assert_eq!(a, TscFeatures::none());
}

#[cfg(target_arch = "x86_64")]
#[test]
fn every_read_sequence_moves_forward_on_one_thread() {
    let mut last = read_tsc();
    for i in 0..10_000 {
        let t = match i % 3 {
            0 => read_tsc(),
            1 => read_tsc_lfence(),
            _ if TscFeatures::detect().has_rdtscp => read_tscp().0,
            _ => read_tsc_lfence(),
        };
        assert!(t >= last, "read {i} went back: {t} < {last}");
        last = t;
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn rdtscp_aux_looks_like_a_cpu_id() {
    if !TscFeatures::detect().has_rdtscp {
        return;
    }
    // The aux value is the OS's CPU id, so it may change between reads as
    // the thread migrates; it must always be a small integer.
    for _ in 0..100 {
        let (_, aux) = read_tscp();
        assert!(aux < 1 << 16, "aux {aux} is not a CPU id");
    }
}
