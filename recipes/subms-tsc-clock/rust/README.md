# TSC clock - Rust

A calibrated x86 time-stamp counter clock. A read is `RDTSC` (about 7 ns) or a
fenced variant (about 10 ns); the difference of two reads converts to
nanoseconds through a fixed-point multiplier measured against `Instant`, and
the calibration carries its own error bound in ppm. When the counter is not
invariant, or the target is not `x86_64`, the clock runs on `Instant` and says
so.

Part of the [submillisecond.com cookbook](https://www.submillisecond.com/cookbook/recipes/subms-tsc-clock). Zero external dependencies; `std` only.

## Install

```toml
[dependencies]
subms-tsc-clock = "0.10"
```

## Quickstart

```rust
use std::time::Duration;
use subms_tsc_clock::TscClock;

let clock = TscClock::calibrate(Duration::from_millis(20));
let t0 = clock.now_ticks();
// ... the code being timed ...
let t1 = clock.now_ticks();
println!("{} ns, source {}", clock.elapsed_nanos(t0, t1), clock.source().as_str());
```

```sh
cargo test --all-features
cargo run --release --example sample_app
```

## Public API

- `TscClock::calibrate(window)`, `calibrate_with(mode, window)`, `from_calibration(cal, mode)`, `monotonic()`
- `TscClock::now_ticks`, `ticks_to_nanos`, `elapsed_nanos`, `now_nanos`
- `TscClock::source`, `is_tsc_available`, `mode`, `calibration`, `features`
- `Calibration::from_samples(start, end, resolution_ns)`, `from_frequency(hz, ppm)`, `identity()`
- `Calibration::hz`, `mult`, `error_ppm`, `span_ns`, `ticks_to_nanos`, `nanos_to_ticks`, `error_bound_nanos`, `to_json`
- `TscFeatures::detect`, `none`, `usable`; `tsc_hz_from_leaf15`
- `raw::read_tsc`, `read_tsc_lfence`, `read_tscp` (x86_64 only)
- `ClockSource`, `ReadMode`, `ClockSample`, `CalibrationError`, `reference_resolution_ns`

## Files

- `src/raw.rs` - the three read sequences and the CPUID bits.
- `src/calibration.rs` - the fixed-point conversion and the error bound.
- `src/clock.rs` - `TscClock`, sampling, and the fallback.
- `src/*_tests.rs` - the unit tests, beside each module.
- `examples/sample_app.rs` - an order's hops stamped in ticks, converted afterwards.
- `examples/perf_main.rs` and `tests/sub_millisecond_bench.rs` - the bench, behind the `harness` feature.

## License

Dual-licensed under MIT OR Apache-2.0.
