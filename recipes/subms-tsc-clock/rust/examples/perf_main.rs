use std::io;
use std::process::ExitCode;
use subms::{SubMsBenchParams, benchmark};
use subms_tsc_clock::recipe::TscClockRecipe;

fn main() -> ExitCode {
    let params = SubMsBenchParams::from_stdin();
    let mut h = benchmark(&TscClockRecipe, &params);
    h.add_meta("subms.recipe.slug", "subms-tsc-clock");
    h.add_meta("subms.recipe.category", "timing");
    h.write_json(&mut io::stdout().lock()).expect("write json");
    ExitCode::SUCCESS
}
