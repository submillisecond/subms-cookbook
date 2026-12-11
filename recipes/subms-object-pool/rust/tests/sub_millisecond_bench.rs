#![cfg(feature = "harness")]

use subms::{SubMsBenchAssertion, SubMsBenchParams, assert_p99_under, run_bench};
use subms_object_pool::recipe::ObjectPoolRecipe;

const ONE_MS_NS: u64 = 1_000_000;

#[test]
fn sub_millisecond_bench() {
    let params = SubMsBenchParams {
        entries: 100_000,
        warmup: 1_000,
        seed: 0,
        ..Default::default()
    };
    let h = run_bench(&ObjectPoolRecipe, &params);
    assert_p99_under(
        &h,
        &[
            SubMsBenchAssertion {
                stage: "acquire",
                p99_ns_max: ONE_MS_NS,
            },
            SubMsBenchAssertion {
                stage: "release",
                p99_ns_max: ONE_MS_NS,
            },
        ],
    )
    .unwrap();
}
