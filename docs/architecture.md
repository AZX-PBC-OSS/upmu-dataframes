# Architecture

## Overview

upmu-dataframes is a single-binary Rust CLI that handles IEEE C37.118.2 synchrophasor data in four directions:

```
LBNL CSV ─── parse ──┐
                      ├── enrich (Fortescue, freq/ROCOF) ─── serialize ─── .c37 binary
Synthetic gen ────────┤                                          │
                      │                                          │
LBNL archive .gz ─────┘  (streaming mux → pipeline)             │
                                                                 │
Corpus gen ─── parameter matrix ─── synthetic gen (×N files) ─── .c37 binaries + manifest.json
                                                                 │
.c37 binary ─── deserialize ─── inspect / export CSV             │
                                                                 │
.c37 original + .c37 decompressed ─── verify ─── report (text/JSON)
```

## Module Layout

```
src/
├── main.rs                 # CLI dispatch (clap)
├── lib.rs                  # Public API surface
│
├── c37118/                 # IEEE C37.118.2 protocol implementation
│   ├── types/              # Pure domain types (no I/O)
│   │   ├── protocol.rs     # FrameType, SyncWord, constants
│   │   ├── format.rs       # DataType (Int16/Float32), PhasorNotation, FormatFlags
│   │   ├── status.rs       # StatWord, DataError, TimeQualityIndicator, TriggerReason
│   │   ├── config.rs       # NominalFreq, PhUnit, AnUnit, DigUnit
│   │   ├── time.rs         # TimeQuality, FracSec
│   │   └── phasor.rs       # PhasorPolar, PhasorRectangular, PhasorData
│   │
│   ├── common.rs           # CRC-16/IBM-3740 + 14-byte common header serializer
│   ├── config_frame.rs     # CFG-1/CFG-2 frame serializer + PmuConfigBuilder
│   ├── cfg3_frame.rs       # CFG-3 frame serializer (TLV-based)
│   ├── data_frame.rs       # Data frame serializer (float32/int16, polar/rect)
│   ├── header_frame.rs     # Header frame serializer (ASCII text)
│   ├── command_frame.rs    # Command frame serializer
│   ├── scales.rs           # Int16 scaling constants
│   ├── error.rs            # C37Error enum (thiserror)
│   │
│   └── parser/             # Binary deserializer (reverse of serializers)
│       ├── safe_read.rs    # SafeReader bounds-checked reader + validation constants
│       ├── common.rs       # parse_common_header, validate_crc, split_frame
│       ├── config_frame.rs # parse_config_frame (CFG-1 and CFG-2, same payload)
│       ├── cfg3_frame.rs   # parse_config_frame3 (TLV-based)
│       ├── data_frame.rs   # parse_data_frame
│       ├── header_frame.rs # parse_header_frame (ASCII text)
│       ├── command_frame.rs # parse_command_frame
│       └── stream.rs       # parse_stream, parse_stream_with_stats, parse_frames
│
├── cli/                    # Subcommand handlers (one per file)
│   ├── convert.rs          # LBNL CSV → C37.118 binary
│   ├── batch.rs            # Batch directory conversion
│   ├── generate.rs         # Synthetic data generation
│   ├── corpus.rs           # Diverse test corpus generation
│   ├── inspect.rs          # Binary inspection + CSV export
│   ├── verify.rs           # Compression verification
│   ├── import_archive.rs   # LBNL archive → C37.118 binary
│   └── download_archive.rs # Download LBNL archive files
│
├── csv_input/              # LBNL CSV data source (event library)
│   ├── lbnl.rs             # CSV reader + header validation
│   ├── lbnl_format.rs      # Format constants (8 phasors, 0 analog, 0 digital)
│   └── enrichment.rs       # Fortescue + freq/ROCOF derivation → EnrichedPmuRecord
│
├── archive/                # LBNL continuous archive data source
│   ├── channel_reader.rs   # Single-channel gzip streaming reader
│   ├── mux.rs              # 12-channel lockstep multiplexer → ArchiveSample
│   └── pipeline.rs         # Streaming sample → C37.118 frame conversion
│
├── synthetic/              # Synthetic data generation
│   ├── config.rs           # SyntheticConfig + validation
│   ├── generator.rs        # Per-phase waveform generation + modifier accumulation
│   ├── presets.rs          # random_mix and all-scenarios presets
│   └── scenario/           # Composable power system scenarios
│       ├── types.rs        # Phase, FaultType, ScenarioInstance, FrameModifiers
│       ├── voltage.rs      # VoltageSag, VoltageSwell, CapSwitching
│       ├── current.rs      # MotorStart, PvCloudTransient, NearZeroCurrent
│       ├── frequency.rs    # FrequencyEvent, AngleJump
│       ├── fault.rs        # UnbalancedFault (L-G, L-L, L-L-G)
│       ├── encoding.rs     # Int16Boundary, TimestampRollover
│       ├── status.rs       # SyncLoss, ConfigChangePending, DataQuality, Trigger, GpsUnlock, LeapSecond, InvalidMeasurement
│       └── timing.rs       # MissedFrames, DuplicateFrames, TimingJitter
│
├── phasor_math.rs          # Fortescue transform, phase unwrap, frequency derivation
└── verify.rs               # Compression verification framework
```

## Key Design Decisions

### Serializer/Parser Duality

Every frame type has both a serializer (`write_*`) and parser (`parse_*`). Round-trip tests prove they are mutually consistent — serialize a frame, deserialize it, compare field-by-field.

### Types vs. Serialization Separation

`c37118/types/` contains pure domain types with no `Write` or `Read` impls. Serialization lives in `common.rs`, `config_frame.rs`, `cfg3_frame.rs`, `data_frame.rs`, `header_frame.rs`, and `command_frame.rs`. This keeps types reusable and testable without I/O.

### Builder Pattern for Configuration

`PmuConfigBuilder` provides a fluent API for constructing `PmuConfig`:

```rust
let config = PmuConfigBuilder::new()
    .stn("LBNL-uPMU")
    .idcode(1)
    .format_flags(FormatFlags::new(
        PhasorNotation::Polar,
        DataType::Float32,  // phasors
        DataType::Float32,  // analogs
        DataType::Float32,  // frequency
    ))
    .phasors(names, units)
    .analogs(analog_names, analog_units)
    .digital_count(1)
    .digital_units(dig_units)
    .nominal_freq(NominalFreq::Hz60)
    .config_count(1)
    .build()?;
```

### One File Per Subcommand

Each CLI subcommand lives in its own file under `cli/`. New subcommands can be added without touching existing handlers.

### Scenario Composition

Synthetic data generation uses a composable modifier system. Each scenario type implements a `compute()` function that returns `FrameModifiers` for a given frame index. Multiple scenarios can be active simultaneously -- their modifiers are accumulated per-frame:

- `v_factor` / `i_factor`: multiplied (stacking two 0.8x sags gives 0.64x)
- `v_offset` / `angle_offset` / `freq_offset`: added
- `i_override` / `freq_override`: last-applied wins
- `stat_override` / `time_quality_override` / `phasor_override`: last-applied wins
- `skip_frame` / `duplicate_frame`: OR'd (any scenario can trigger)
- `timestamp_jitter_ns`: accumulated additively

The generator computes per-phase voltages, currents, and angles independently, allowing scenarios like unbalanced faults to affect individual phases.

### Enrichment Pipeline

LBNL CSV data goes through an enrichment step before serialization:

1. Parse raw CSV → `LbnlPhasorRecord` (3-phase V/I angles + magnitudes)
2. Compute positive sequence via Fortescue transformation
3. Derive frequency from voltage-A angle rate of change
4. Derive ROCOF from frequency deviation rate of change
5. Set status word (sync, sag/swell flags from CSV)
6. Output `EnrichedPmuRecord` with all 8 phasors + freq + ROCOF

## Data Flow: Convert

```
CSV file
  → read_lbnl_csv()           # csv_input/lbnl.rs
  → Vec<LbnlPhasorRecord>
  → enrich_lbnl_records()      # csv_input/enrichment.rs
  → Vec<EnrichedPmuRecord>
  → build CFG-2 frame          # c37118/config_frame.rs
  → for each record:
      → enriched_to_pmu_data() # csv_input/enrichment.rs
      → write_data_frame()     # c37118/data_frame.rs
  → write all to output file
```

## Data Flow: Import Archive

```
12 × .gz files (one per channel)
  → ChannelReader::open() per file     # archive/channel_reader.rs
  → ChannelMux::open()                 # archive/mux.rs
  → (optional) mux.skip_samples()      # --offset time slicing
  → ArchivePipeline::new()             # archive/pipeline.rs
  → loop pipeline.next_frame():
      → mux.next_sample()              # lockstep read across 12 channels
      → ArchiveSample (12 raw values)
      → degrees → radians
      → build 6 raw phasors (VA/VB/VC, IA/IB/IC)
      → positive_sequence() → V+, I+
      → derive_frequency_sample()      # single-sample, streaming
      → derive_rocof_sample()
      → PmuData → write_data_frame()
  → write to output (with chunking if --chunk-duration set)
```

The archive pipeline never accumulates frames in memory. Each sample is read, enriched, serialized, and written before the next is read.

## Data Flow: Synthetic Generation

```
SyntheticConfig
  → validate()                        # config.rs — IDCode uniqueness, range checks, scenario fitting
  → build_config_frame2()             # config.rs — dynamic phasor names/units, analog/digital, multi-PMU
  → generate_synthetic_stream():      # generator.rs
      for each frame:
        → compute scenario modifiers   # scenario/*.rs — accumulate FrameModifiers from all active scenarios
        → check skip_frame (timing)    # timing scenarios can suppress frame emission
        → for each PMU:
            → compute 3-phase V/I with noise + scenario modifiers
            → positive_sequence() → V+, I+
            → wrap angle to [-π, π]
            → apply phasor_override (NaN/zero for invalid measurement)
            → convert polar → rectangular if configured
            → generate analog channels (random walk, discrete step, derived power)
            → generate digital words (state machine + fault correlation)
        → apply StatWord/TimeQuality overrides
        → apply timestamp jitter
        → serialize DataFrame
        → (optional) emit duplicate frame
  → write_synthetic_stream():         # generator.rs
      → serialize CFG-2
      → for each frame:
          → (optional) re-emit CFG-2 at retransmit interval
          → write data frame bytes
```

Per-PMU state (analog values, digital states, noise RNGs) is independent — each PMU has its own seeded RNG and state vectors. Scenarios are shared across PMUs (grid-wide events).

## Data Flow: Corpus Generation

```
CorpusPreset (small/medium/large)
  → generate_parameter_sets()         # corpus.rs — Latin hypercube sampling across 12 parameter axes
  → for each ParameterSet:
      → resolve_scenarios()           # check if scenarios fit duration, warn if not
      → build_synthetic_config()      # map parameters to SyntheticConfig
      → generate + write stream       # reuses synthetic generation pipeline
  → write manifest.json              # records actual parameters and placed scenarios per file
```

The parameter matrix covers: data rate, duration, phasor count, phasor/analog/freq encoding, notation, nominal frequency, analog/digital presets, PMU count, scenarios, config count, TIME_BASE, and CFG-2 retransmit interval. Latin hypercube sampling ensures every axis value appears in multiple files without generating the full cartesian product.

## Data Flow: Verify

```
original.c37    → parse_stream_with_stats() → ParsedCfg2 + Vec<ParsedDataFrame>
decompressed.c37 → parse_stream_with_stats() → ParsedCfg2 + Vec<ParsedDataFrame>

compare:
  1. CFG-2 must match (byte-identical)
  2. Frame count must match
  3. For each frame pair:
     - exact mode: byte-identical
     - lossy mode: phasor/freq/ROCOF within tolerances
  4. Generate VerifyReport (text or JSON)
```

## Frame Sizes

| Encoding | Phasors | Analog | Digital | Frame Size |
|----------|---------|--------|---------|------------|
| float32 polar | 8 | 0 | 0 | 90 bytes |
| int16 polar | 8 | 0 | 0 | 54 bytes |
| float32 polar | 8 | 4 | 1 | 110 bytes |
| float32 polar | 16 | 0 | 0 | 154 bytes |

Frame size per PMU = 2 (STAT) + phasors×(8 or 4) + analogs×(4 or 2) + digitals×2 + (8 or 4) (FREQ+DFREQ)

Total frame = 14 (header) + Σ per-PMU sizes + 2 (CRC)

Multi-PMU frames contain one data block per PMU within a single frame.

## Configuration Validation

`SyntheticConfig::validate()` checks before generation:

- PMU count in range 1–256
- Base IDCode in range 1–65534
- Per-PMU resolved IDCodes (base + index + offset) unique and valid
- Data rate non-zero
- Duration, voltage, current positive
- Noise parameters in valid ranges
- Phasor count in range 1–16

Invalid configurations return typed errors (`SyntheticConfigError`) rather than panicking.

## Error Handling

- Library functions return `Result<T, C37Error>` (thiserror-derived enum)
- CLI uses `anyhow::Result` for ergonomic error propagation
- Errors are descriptive: frame size mismatches include expected vs. actual, CRC errors include computed vs. stored values
