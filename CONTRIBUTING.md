# Contributing

## Development Setup

1. Install Rust 1.85+ via [rustup](https://rustup.rs/)
2. Clone the repository with submodules (needed for LBNL test data):

```bash
git clone --recurse-submodules https://github.com/AZX-PBC-OSS/upmu-dataframes.git
cd upmu-dataframes
```

3. Build and test:

```bash
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
```

Some tests depend on the LBNL event library submodule at `vendor/pmu_event_library/`. If you cloned without `--recurse-submodules`, run:

```bash
git submodule update --init
```

## Code Standards

- **Rust Edition 2024** (stable 1.85+)
- All code must pass `cargo clippy --all-targets -- -D warnings` with zero warnings
- All code must pass `cargo test` before committing
- Use strong types — avoid `as` casts where possible, prefer `From`/`Into`/`TryInto`
- Keep files small and focused — one concern per module
- No unnecessary comments; write self-documenting code
- Doc comments (`///`) on all public types and functions

## Architecture

The codebase follows a strict separation of concerns:

- **`c37118/types/`** — Domain types with no serialization logic
- **`c37118/common.rs`, `config_frame.rs`, `data_frame.rs`** — Serializers (write direction)
- **`c37118/parser/`** — Deserializers (read direction)
- **`c37118/scales.rs`** — Int16 scaling constants and helpers
- **`csv_input/`** — LBNL CSV event library parser and enrichment
- **`archive/`** — LBNL continuous archive streaming reader and multiplexer
- **`synthetic/`** — Synthetic data generation (config, generator, scenarios, presets)
- **`cli/`** — CLI subcommand handlers (one file per subcommand)
- **`phasor_math.rs`** — Fortescue transformation, phase unwrap, frequency derivation
- **`verify.rs`** — Compression verification framework

See [docs/architecture.md](docs/architecture.md) for data flow diagrams and design decisions.

## Testing

- Unit tests live alongside their modules (`#[cfg(test)]`)
- Integration tests live in `tests/`
- Round-trip tests verify serialize → deserialize consistency
- Always test both float32 and int16 encoding paths
- Scenario tests verify per-frame modifier behavior

Run the full test suite:

```bash
cargo test
```

## Adding a New CLI Subcommand

1. Create `src/cli/your_command.rs` with an `Options` struct and `run()` function
2. Add the subcommand variant to `Commands` enum in `src/main.rs`
3. Add corresponding `Args` struct with clap derives
4. Wire it up in `main()` match block
5. Add integration tests in `tests/`

## Adding a New Scenario

Scenarios are composable modifiers applied per-frame during synthetic generation:

1. Add a variant to the `Scenario` enum in `src/synthetic/scenario/mod.rs`
2. Implement `compute()` in the appropriate file under `scenario/` (voltage, current, frequency, fault, status, timing, or encoding)
3. Register the scenario name in `scenario_from_name()` and add a default duration in `scenario_default_duration()`
4. Add it to the `all_scenarios()` preset in `src/synthetic/presets.rs`
5. Add tests in `tests/synthetic_scenarios.rs`

Each scenario's `compute()` returns a `FrameModifiers` struct. Multiple active scenarios are accumulated per-frame — voltage/current factors multiply, offsets add, overrides use last-wins.

## IEEE C37.118.2 Reference

Key spec details for contributors:

- CRC: CRC-16/IBM-3740 (poly=0x1021, init=0xFFFF). Test: `"123456789"` → `0x29B1`
- All multi-byte fields are big-endian (network byte order)
- Station names: null-padded to 16 bytes (not space-padded)
- SYNC byte 0 is always `0xAA`; byte 1 encodes frame type and version
- FRACSEC fraction is scaled by TIME_BASE (configurable, default 1,000,000)

Reference links and descriptions are in [`docs/reference/README.md`](docs/reference/README.md).

> **Warning**: The bundled `crc16_ccitt_reference.html` uses a different CRC variant (init=0x0000). Always use the IEEE standard's CRC parameters.

## Pull Requests

- Keep PRs focused on a single concern
- Include tests for new functionality
- Ensure `cargo test` and `cargo clippy --all-targets -- -D warnings` pass
- Update documentation if adding or changing CLI flags
