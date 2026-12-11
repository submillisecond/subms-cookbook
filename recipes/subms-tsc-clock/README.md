# TSC clock

A calibrated x86 time-stamp counter clock. Reading the counter costs about 7 ns
with `RDTSC` and 11 to 13 ns with a fence, against about 24 ns for
`Instant::now`. The difference of two reads converts to nanoseconds through a
32.32 fixed-point multiplier measured against the monotonic clock, and every
calibration carries an error bound in ppm. When CPUID does not report an
invariant counter the clock runs on the monotonic clock and says so.

Part of the [submillisecond.com cookbook](https://www.submillisecond.com/cookbook/recipes/subms-tsc-clock) - a `timing` recipe. Rust + Java, byte-equivalent JSON contract, zero runtime dependencies (`std` / JDK only; the perf harness is an opt-in Cargo feature).

## Install

```toml
# Cargo.toml
subms-tsc-clock = "0.10"
```

```xml
<!-- Maven -->
<dependency>
  <groupId>com.submillisecond.recipes</groupId>
  <artifactId>subms-tsc-clock</artifactId>
  <version>0.10.0</version>
</dependency>
```

## What the Java port does

The JVM cannot execute `RDTSC`. Reaching it takes JNI or the Foreign Function
API with a native library, and either breaks the zero-runtime-dependency rule,
so the Java `TscClock` reads `System.nanoTime` and reports `NANO_TIME` from
`source()` and `false` from `isTscAvailable()` on every clock it builds.
`Calibration` is a full port: given ticks a native process stamped and the
frequency it recorded, it produces the same nanoseconds, error bound and JSON
as the Rust crate. On Windows `nanoTime` steps in 100 ns increments, which
`TscClock.referenceResolutionNanos()` measures.

## Docs, design, and measured benchmarks

The full writeup lives at:

**https://www.submillisecond.com/cookbook/recipes/subms-tsc-clock**

## Layout

- [`rust/`](./rust/) - Rust edition 2024, `std`-only library (crate `subms_tsc_clock`).
- [`java/`](./java/) - JDK 21 (`com.submillisecond.recipes.tscclock`).

## Thread safety

A `TscClock` is immutable after construction. Share it or copy it across
threads freely; reads take no lock and write nothing.

## License

Dual-licensed under [MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE), at your option.
