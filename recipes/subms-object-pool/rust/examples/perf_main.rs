//! Run the object-pool perf workload via the standard `subms` harness.
//!
//! ```sh
//! cat <<EOF | cargo run --release --example perf_main --features harness
//! entries=500000
//! warmup=5000
//! seed=0
//! EOF
//! ```

use std::io;
use std::process::ExitCode;

use subms::{SubMsBenchParams, benchmark};
use subms_object_pool::recipe::ObjectPoolRecipe;

fn main() -> ExitCode {
    let params = SubMsBenchParams::from_stdin();
    let mut h = benchmark(&ObjectPoolRecipe, &params);
    h.add_meta("subms.recipe.slug", "subms-object-pool");
    h.add_meta("subms.recipe.category", "memory");
    h.write_json(&mut io::stdout().lock()).expect("write json");
    ExitCode::SUCCESS
}
