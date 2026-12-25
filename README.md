# Navelect CircuitScope

**Design. Analyze. Visualize. Understand.**

A native, local-first, power-electronics-first PCB engineering workspace.
CircuitScope imports an ordinary KiCad project, reads the real board, schematic
and BOM data, and lets you inspect and analyze it in a shared 2D/3D view — with
an architecture built for solver-backed analysis rather than simulated-looking
decoration.

![Navelect CircuitScope welcome screen](docs/images/welcome.png)

> **Power-analysis preview (0.1.0).** Import, structural validation, 2D/3D
> visualisation, board-plane thermal, first-order signal integrity and a first
> power-component/loss workflow are implemented. The power slice reads
> schematic symbols and BOM tables (CSV/TSV/XLSX), reconciles them with board
> footprints, labels field provenance, computes first-order component losses,
> imports LTspice CSV/TXT waveforms and can feed the resulting losses into the
> thermal solver. It is not full schematic connectivity, datasheet extraction,
> a complete power simulator, a 3D CFD/EM solver or manufacturing sign-off.
> Every displayed physical value comes from a computed model with visible
> assumptions and limits.

## What works today

- **KiCad-native import** — `.kicad_pcb` files using the KiCad 6+ S-expression
  format (tested with KiCad 7-style and KiCad 10 files), including name-only
  KiCad 10 nets and legacy numeric net tables. Project
  resolution understands `.kicad_pro`, `.kicad_pcb` and project folders.
- **Real geometry** — board outline and cutouts, copper layers, stackup,
  footprints, pads, tracks (including arcs), vias, zones/fills, silkscreen and
  other graphical layers, 3D model references and component metadata.
- **A dark engineering workbench** — layer explorer, component/net/issues
  navigator, provenance-aware inspector and a contextual toolbar.
- **Interactive 2D** — top/bottom views, layer visibility, net highlighting,
  component labels with collision avoidance, scale bar, distance measurement
  and hit-testing for footprints, pads, tracks and vias.
- **Interactive 3D** — a real `wgpu` renderer with depth testing and MSAA,
  orbit/pan/zoom, camera presets, click picking, component selection, net
  highlighting, an assembled board view and an exploded layer-stack view.
- **Board thermal analysis (first slice)** — steady-state 2D finite-volume
  conduction in the board plane with top/bottom convection, stackup copper
  coverage and explicit heat sources. The result is shown as a 2D/3D heatmap
  with hotspot and numeric read-out, readiness blockers, warnings and
  assumptions.
- **Signal integrity (first slice)** — selected-net outer-layer microstrip
  extraction from the board stackup with reference-plane coverage checks
  (`Z0`, effective εr, delay), plus an ideal-lossless transmission-line step
  response with source/load impedances, reflections and an animated/scrubbable
  waveform.
- **Power project understanding (first slice)** — schematic symbol/property
  import, BOM import for CSV/TSV/XLSX, reconciliation with board footprints and
  a component inventory with MPN/manufacturer/datasheet/value provenance,
  classification and explicit missing-field reporting. Power-topology output
  is a labelled component-mix hypothesis that requires confirmation.
- **Operating profiles and component losses** — reusable profiles for input/
  output conditions, switching frequency, duty cycle, ambient and cooling;
  first-order MOSFET conduction/switching/gate-drive, diode, inductor DCR,
  capacitor ESR and resistor I²R models with breakdown and partial-result
  warnings.
- **LTspice waveform workflow** — import LTspice text/CSV exports, choose the
  time-aligned voltage and current signals, inspect sample count/time window
  and RMS current, and assign the signed average V×I dissipation to a selected
  component. The active profile's loss table can replace the Thermal heat
  sources, set ambient and immediately solve the thermal case.
- **An honest import audit** — structural findings are shown separately from
  solver data. KiCad DRC and electrical sign-off are not claimed.
- **Offline by design** — no account, API key, AI provider or network service
  is required for core functionality.

### Deliberate limits in this preview

- 3D component bodies are **visual package envelopes** derived from package
  type. STEP/VRML tessellation is not implemented yet.
- Custom pads are approximated by their bounding envelope.
- **Project-understanding scope** — schematic net connectivity is not
  reconstructed. Component classes and topology hints come from references,
  symbol/property metadata, BOM fields and component text, so topology hints
  require confirmation. Datasheet contents are not fetched or parsed; MPN,
  manufacturer, LCSC and datasheet fields are shown only when present in the
  imported files. A persistent cross-project component database/cache is not
  implemented yet.
- **BOM scope** — BOM discovery scans project-root files. Spreadsheet input
  imports the first sheet containing a recognized reference header; provider
  lookups and current-price/stock data are not implemented.
- `.kicad_pro` is resolved and JSON-validated, but its semantic project
  settings (net classes, text variables, design-rule overrides) are not yet
  surfaced.
- **Thermal scope** — the solver currently models steady-state board-plane
  conduction with top/bottom convection. It does not model package, junction
  or case temperatures, radiation, airflow/CFD, vertical via conduction or
  transient heating.
- **Signal-integrity scope** — only zero-thickness outer-layer microstrip
  extraction and an ideal lossless step response are implemented. Inner-layer
  stripline, coplanar coupling, conductor thickness, solder mask, dispersion,
  conductor/dielectric loss, branching/stub topology, crosstalk, eye diagrams
  and full-wave EM extraction are not yet implemented.
- **Power-loss scope** — component losses are first-order estimates. MOSFET
  switching loss requires Eon/Eoff and an operating-profile switching
  frequency; gate-drive loss requires gate charge/voltage. Temperature
  dependence, body-diode/reverse-recovery, inductor AC/core loss and
  frequency/temperature-dependent capacitor ESR are not modeled yet. LTspice
  input is text/CSV only (not binary `.raw`), and the tool does not simulate a
  circuit or infer operating currents from component ratings.
- **Operating-profile scope** — the suggested profiles start with empty
  electrical values. Nothing is invented: the user supplies the conditions
  that matter for the board. In this slice, switching frequency drives the
  switching-loss terms and ambient drives the thermal apply; the remaining
  fields (voltages, load, duty, cooling, mode) are recorded context and do not
  automatically derive currents or convection.
- Reports, saved projects, full solver orchestration and the external
  higher-fidelity engines are later phases. See [ROADMAP.md](ROADMAP.md).
- Windows and macOS builds are not yet verified, and CI is not configured yet.

## Quick start — Fedora

Tested primarily on Fedora Linux with Rust stable.

```bash
# Rust 1.95 or newer is required for eframe/egui 0.38.
rustup toolchain install stable
cargo install --path crates/cs-app          # installs `circuitscope` into ~/.cargo/bin

# Or run directly:
cargo run --release -- /path/to/project.kicad_pro
cargo run --release -- /path/to/board.kicad_pcb --view 3d

# Or build and install a desktop entry for the current user:
scripts/install-local.sh
```

The installer registers an app-menu entry using the absolute installed binary
path, so it does not depend on `~/.local/bin` being in the GUI session's PATH.
If you prefer a terminal launch: `~/.local/bin/circuitscope`.

A GPU-capable Vulkan driver is recommended. On a machine without hardware
Vulkan, Mesa's software rasterizer (`llvmpipe`) is sufficient to run but slow.
Minimal desktop sessions may need an XDG desktop portal for the native
open-file dialog; dragging a project onto the window still works.

### Command line

```text
circuitscope [PROJECT] [OPTIONS]

  -p, --project <PATH>       .kicad_pro, .kicad_pcb or a KiCad project folder
      --view <2d|3d>         initial view
      --side <top|bottom>    initial 2D side
      --scene <board|stack>  initial 3D structure
      --preset <iso|top|bottom>
      --select <ITEM>        reference (e.g. Q1 or U1), or ref:, net:, layer:,
                             pad:<ref>:<pin>, track:, via:, zone:, footprint:
      --screenshot <PATH>    render one frame to PNG and exit (QA)
      --width <PX>           initial window width (default 1440)
      --height <PX>          initial window height (default 900)
      --panel <layers|parts|nets|issues|analysis>
      --power <REF=W>        component power for the thermal model (repeatable)
      --ambient <C>          thermal ambient temperature (default 25 °C)
      --convection <W/M2K>   per-surface convection coefficient (default 10)
      --grid <MM>            thermal grid cell size (default 0.5 mm)
      --solve-thermal        run the board-level steady-state thermal solver
      --analysis <thermal|signal|power>
                             initial simulation mode
      --analyze-signal       run the first-order microstrip signal analysis
      --waveform <PATH>      load an LTspice CSV/TXT waveform into Power analysis
  -h, --help
  -V, --version
```

Example:

```bash
circuitscope board.kicad_pcb --view 3d --scene stack --preset iso
circuitscope board.kicad_pcb --select net:GND --view 2d

# Board-plane thermal with a selected component as heat source
circuitscope board.kicad_pcb --view 2d --panel analysis --select ref:U1 \
  --power U1=0.5 --solve-thermal

# First-order microstrip step response on a selected net
circuitscope board.kicad_pcb --view 2d --panel analysis --select net:/VCC \
  --analysis signal --analyze-signal

# Power-project inventory, LTspice waveform and loss workflow
circuitscope board.kicad_pcb --view 2d --panel analysis --select ref:Q1 \
  --analysis power --waveform ltspice_export.csv
```

## Architecture in one minute

```text
cs-core      UI-independent board model, units, validation findings
cs-kicad     S-expression reader + KiCad board/schematic/BOM importer
cs-analysis  thermal, signal-integrity, component-intelligence and loss engines (no UI)
cs-app       eframe/egui workbench, 2D canvas, wgpu 3D renderer, inspector
```

- 2D and 3D are two views of the same immutable `Board` and the same
  triangulated copper/outline cache.
- The 3D viewport is rendered offscreen with its own depth buffer and MSAA,
  then composited by egui. It does not misuse egui's 2D pipeline for 3D.
- Import runs on a background thread; UI interactions never block on file
  parsing.
- Analysis engines live in the UI-independent `cs-analysis` crate. They own
  physics, component reconciliation/provenance, operating profiles, loss
  models, waveform normalization, readiness checks and result types; `cs-app`
  owns analysis state, overlays, waveforms and interaction. Full 3D/CFD/EM
  solvers are not wired; the external candidates and limits are in
  [SIMULATION_ENGINES.md](SIMULATION_ENGINES.md).

Full details: [ARCHITECTURE.md](ARCHITECTURE.md),
[PROJECT_CONTEXT.md](PROJECT_CONTEXT.md), [TECH_STACK.md](TECH_STACK.md).

## Verification

The deterministic test suite uses two synthetic KiCad boards (KiCad 10
name-only nets and a legacy numeric-net format). The importer has also been
validated against external real projects:

| Project | Layers | Footprints | Pads | Tracks | Vias | Nets |
|---|---:|---:|---:|---:|---:|---:|
| SGP40-D-R4 | 2 | 15 | 35 | 80 | 5 | 5 |
| sneaky_assistant | 4 | 60 | 256 | 425 | 57 | 67 |
| Chill_vandu | 2 | 59 | 206 | 433 | 61 | 67 |
| 4-switch_buck_boost | 0 | 0 | 0 | 0 | 0 | 0 |

The four-switch buck-boost project provided as a reference currently has an
**empty placeholder `.kicad_pcb`** (its schematic and libraries are present).
CircuitScope imports it correctly as an empty board and reports the missing
geometry; no board has been fabricated from the schematic. Its populated
schematics and the supplied XLSX BOM were used to validate automatic power
project understanding: 168 schematic components and, with the BOM alongside the
project, 208 inventory components, 184 BOM matches and 142 MPNs. The topology
hint is deliberately marked low-confidence because schematic net connectivity
is not parsed, and no thermal result is claimed without PCB geometry.

The rotation and back-side placement convention was verified by checking that
imported pad centres land near same-net track endpoints/vias across real
boards: 74.3 %, 66.8 % and 90.3 % of the testable pad centres respectively.
This is intentionally a connectivity regression check, not an accuracy claim
about electrical simulation. See [docs/VALIDATION.md](docs/VALIDATION.md).

```bash
cargo test --workspace --locked

export CIRCUITSCOPE_REFERENCE_PCB=/path/to/board.kicad_pcb
cargo test -p circuitscope-kicad --test import_boards imports_optional_real_board -- --nocapture
```

At the 0.1.0 snapshot this is **79 tests**, all passing. The suite now covers
analytical thermal balance, microstrip/reflection waveforms, schematic and
BOM parsing (CSV/TSV/XLSX), component provenance and classification, loss
models, LTspice waveform normalization, operating profiles and the
loss-to-thermal path in addition to the foundation tests. With Rust 1.101.0,
`cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` also pass.

## Documentation

- [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md) — mission, current status, handoff
  context, constraints and next priorities.
- [ARCHITECTURE.md](ARCHITECTURE.md) — modules, data flow, coordinate
  conventions, rendering and extension points.
- [ROADMAP.md](ROADMAP.md) — phases and exit criteria.
- [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md) — what is done, what is not,
  verified tests and known issues.
- [TECH_STACK.md](TECH_STACK.md) — framework evaluation and versions.
- [DEPENDENCIES.md](DEPENDENCIES.md) — crate/system/font licenses and setup.
- [SIMULATION_ENGINES.md](SIMULATION_ENGINES.md) — solver research, licenses
  and adapter plans.
- [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) — accepted architecture decisions.
- [CONTRIBUTING.md](CONTRIBUTING.md) — development workflow and guardrails.
- [docs/research/PHASE_0_FEASIBILITY.md](docs/research/PHASE_0_FEASIBILITY.md)
  — the technical/feasibility report behind the chosen stack.

## License status

The application's own license has not yet been selected; Cargo metadata
currently marks the workspace `UNLICENSED`. Bundled Inter and JetBrains Mono
fonts are under the SIL Open Font License (license texts are beside the font
files). External solvers are not bundled. Their licenses are evaluated in
[SIMULATION_ENGINES.md](SIMULATION_ENGINES.md). This is not legal advice —
confirm license and distribution choices before shipping.
