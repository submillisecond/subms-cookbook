//! The counter itself: the three read sequences and the CPUID bits that say
//! whether the counter can be used as a clock at all.
//!
//! The reads exist only on `x86_64`. Everywhere else [`TscFeatures::detect`]
//! reports no TSC and [`crate::TscClock`] runs on the monotonic fallback.

#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::{__cpuid, __rdtscp, _mm_lfence, _rdtsc};

/// `RDTSC` with no fence. The cheapest read, and the CPU may execute it
/// before earlier instructions have finished or after later ones have
/// started, so a short region timed with it can come out shorter than it ran.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn read_tsc() -> u64 {
    // SAFETY: RDTSC is part of the x86_64 baseline and has no memory effects.
    unsafe { _rdtsc() }
}

/// `LFENCE; RDTSC`. The fence holds the read back until every earlier
/// instruction has completed locally, which is the start-of-region read.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn read_tsc_lfence() -> u64 {
    // SAFETY: LFENCE is SSE2, part of the x86_64 baseline.
    unsafe {
        _mm_lfence();
        _rdtsc()
    }
}

/// `RDTSCP; LFENCE`, returning the counter and `IA32_TSC_AUX`, which the OS
/// sets to the logical CPU id on Linux and Windows. RDTSCP waits for earlier
/// instructions; the trailing fence stops later ones starting early. This is
/// the end-of-region read. Requires [`TscFeatures::has_rdtscp`].
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn read_tscp() -> (u64, u32) {
    let mut aux = 0u32;
    // SAFETY: callers gate on CPUID 80000001H EDX bit 27.
    let t = unsafe { __rdtscp(&mut aux) };
    unsafe { _mm_lfence() };
    (t, aux)
}

/// What CPUID says about the counter on this machine. Detected once; the
/// bits do not change while the process runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TscFeatures {
    /// CPUID 01H EDX bit 4: the counter exists.
    pub has_tsc: bool,
    /// CPUID 80000001H EDX bit 27: `RDTSCP` exists.
    pub has_rdtscp: bool,
    /// CPUID 80000007H EDX bit 8: the counter ticks at a constant rate in
    /// every P-, C- and T-state. Without it the counter is not a clock.
    pub invariant: bool,
    /// CPUID 01H ECX bit 31: running under a hypervisor, which decides what
    /// the guest's counter does and what the bits above report.
    pub hypervisor: bool,
    /// TSC frequency from CPUID 15H, or 0 when the leaf does not enumerate it.
    pub cpuid_hz: u64,
}

impl TscFeatures {
    /// Every bit false and no frequency: what a target with no TSC reports.
    pub const fn none() -> Self {
        Self {
            has_tsc: false,
            has_rdtscp: false,
            invariant: false,
            hypervisor: false,
            cpuid_hz: 0,
        }
    }

    /// Read the CPUID leaves on this CPU. Returns [`TscFeatures::none`] on a
    /// target that is not `x86_64`.
    pub fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            // A leaf above the reported maximum returns another leaf's data,
            // so each one is range-checked first.
            let max_basic = cpuid(0).eax;
            let max_ext = cpuid(0x8000_0000).eax;
            let l1 = cpuid(1);
            let ext1 = if max_ext >= 0x8000_0001 {
                cpuid(0x8000_0001).edx
            } else {
                0
            };
            let ext7 = if max_ext >= 0x8000_0007 {
                cpuid(0x8000_0007).edx
            } else {
                0
            };
            let cpuid_hz = if max_basic >= 0x15 {
                let l15 = cpuid(0x15);
                tsc_hz_from_leaf15(l15.eax, l15.ebx, l15.ecx)
            } else {
                0
            };
            Self {
                has_tsc: l1.edx >> 4 & 1 == 1,
                has_rdtscp: ext1 >> 27 & 1 == 1,
                invariant: ext7 >> 8 & 1 == 1,
                hypervisor: l1.ecx >> 31 & 1 == 1,
                cpuid_hz,
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            Self::none()
        }
    }

    /// The counter exists and is invariant, so it can back a clock.
    pub const fn usable(&self) -> bool {
        self.has_tsc && self.invariant
    }
}

// `__cpuid` became a safe fn after the crate's 1.85 floor, so the block is
// required there and redundant on newer compilers.
#[cfg(target_arch = "x86_64")]
#[allow(unused_unsafe)]
fn cpuid(leaf: u32) -> core::arch::x86_64::CpuidResult {
    // SAFETY: CPUID is part of the x86_64 baseline.
    unsafe { __cpuid(leaf) }
}

/// TSC frequency from CPUID 15H: `crystal_hz * numerator / denominator`, or 0
/// when any of the three is 0 (the leaf does not enumerate it).
pub const fn tsc_hz_from_leaf15(denominator: u32, numerator: u32, crystal_hz: u32) -> u64 {
    if denominator == 0 || numerator == 0 || crystal_hz == 0 {
        return 0;
    }
    crystal_hz as u64 * numerator as u64 / denominator as u64
}

#[cfg(test)]
#[path = "raw_tests.rs"]
mod tests;
