# Fuzzing the trace reader

Two libFuzzer targets feed arbitrary bytes to the public API:

- `kev_reader`: both `KevReader` and `SortedReader` over an in-memory cursor, every event drained and printed.
- `analyze`: `SortedReader` events through `ichnos_core::Analyzer`, bad events skipped.

Neither may panic, hang or allocate without bound. This directory is its own
Cargo workspace, so `cargo test` at the repository root never builds it.

## Run

Needs a nightly toolchain and `cargo install cargo-fuzz`. From the repository root:

```sh
cargo +nightly fuzz run kev_reader -- -max_total_time=120 -max_len=16384
cargo +nightly fuzz run analyze -- -max_total_time=120 -max_len=16384
```

The seeds in `corpus/<target>/seed-*` are the fixture headers with the
syspage dropped and their first 192 event slots, about 3.5 KB each. New
corpus entries and crash files under `artifacts/` stay out of git.

To replay a crash: `cargo +nightly fuzz run kev_reader artifacts/kev_reader/crash-<hash>`.
Turn each one into a test in `crates/ichnos-kev/tests/malformed.rs` before fixing it.

## On stable

`crates/ichnos-core/tests/arbitrary_bytes.rs` runs the same harness over a few
thousand deterministic pseudo-random and mutated inputs on every `cargo test`.
