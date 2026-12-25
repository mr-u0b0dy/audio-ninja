# Fuzzing Tests for Audio Ninja

Fuzz targets for the core library's parsers that read bytes from the network.
`tests/fuzz_parsers_tests.rs` covers the same parsers with seeded random input on every
test run; these targets are for longer, coverage-guided runs by hand. CI doesn't run them.

## Run

```bash
cargo install cargo-fuzz
cd crates/core

cargo +nightly fuzz list
cargo +nightly fuzz run fuzz_speaker_protocol -- -max_total_time=60
```

## Targets

| Target | Parser |
|--------|--------|
| `fuzz_speaker_protocol` | Native speaker control messages and media packets (`speaker_proto`) |
| `fuzz_time_sync` | Time-sync datagrams (`timesync`) |
| `fuzz_ptp_message` | PTP messages (`ptp`) |

Inputs that crash a target are saved under `artifacts/<target>/`.

## References

- [cargo-fuzz Guide](https://rust-fuzz.github.io/book/cargo-fuzz.html)
