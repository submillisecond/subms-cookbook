# Object pool

A bounded pool of objects built once at start-up and handed out and back on the hot path. Taking a message costs one compare-and-swap. Acquire and release are lock-free on one free list of slot indices whose head word carries a generation tag, which is what keeps the swap safe from ABA. An empty pool hands control back to the caller.

Part of the [submillisecond.com cookbook](https://www.submillisecond.com/cookbook/recipes/subms-object-pool) - a `memory` recipe. Rust + Java, byte-equivalent JSON contract, zero runtime dependencies (`std` / JDK only; the perf harness is an opt-in Cargo feature).

## Install

```toml
# Cargo.toml
subms-object-pool = "0.10"
```

```xml
<!-- Maven -->
<dependency>
  <groupId>com.submillisecond.recipes</groupId>
  <artifactId>subms-object-pool</artifactId>
  <version>0.10.0</version>
</dependency>
```

## Docs, design, and measured benchmarks

The full writeup - implementation walkthrough, design tradeoffs, the quality-bar
contract (reference impl / claim conditions / non-claims), and the p99 numbers
captured on the stated hardware - lives at:

**https://www.submillisecond.com/cookbook/recipes/subms-object-pool**

## Layout

- [`rust/`](./rust/) - Rust edition 2024, `std`-only library (crate `subms_object_pool`).
- [`java/`](./java/) - JDK 21 (`com.submillisecond.recipes.pool`).
- [`.subms/`](./.subms/) - the fleet-captured perf JSON + feature manifests the site renders.

## License

Dual-licensed under [MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE), at your option.
