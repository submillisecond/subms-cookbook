#![cfg(feature = "harness")]

use subms::{SubMsBenchAssertion, SubMsBenchParams, assert_p99_under, run_bench};
use subms_tsc_clock::recipe::TscClockRecipe;

const ONE_MS_NS: u64 = 1_000_000;

#[test]
fn sub_millisecond_bench() {
    let params = SubMsBenchParams {
        entries: 100_000,
        warmup: 1_000,
        seed: 0,
        ..Default::default()
    };
    let h = run_bench(&TscClockRecipe, &params);
    assert_p99_under(
        &h,
        &[
            SubMsBenchAssertion {
                stage: "now_ticks",
                p99_ns_max: ONE_MS_NS,
            },
            SubMsBenchAssertion {
                stage: "ticks_to_nanos",
                p99_ns_max: ONE_MS_NS,
            },
            SubMsBenchAssertion {
                stage: "now_nanos",
                p99_ns_max: ONE_MS_NS,
            },
        ],
    )
    .unwrap();
}
