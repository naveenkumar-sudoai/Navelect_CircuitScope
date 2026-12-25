# Development Status

**Version:** 0.1.0 (Power-analysis preview)<br>
**Status date:** 2026-12-25<br>
**Primary environment:** Fedora Linux 44, Rust stable 1.101.0, `kicad-cli`
10.0.9, Mesa llvmpipe software Vulkan

## Summary

The repository contains a working native Rust application that imports real
KiCad boards, schematics and BOM tables, validates structural data, and lets a
user inspect the actual board interactively in 2D and 3D. The current analysis
slice adds an own steady-state board-plane thermal solver, a first-order
microstrip/stripline, coupled-microstrip and attenuation signal-integrity
model, automatic component inventory with
provenance, operating profiles, first-order component loss models, LTspice
waveform import and a loss-to-thermal workflow. KiCad schematic connectivity is
now extracted through `kicad-cli`, component pin/net data is attached to the
inventory, and supported four-switch/synchronous power stages are recognized
from that connectivity with ideal-CCM operating-point estimates. An optional
external KiTherm adapter now runs real headless 3D thermal cases through
KiTherm/Gmsh and its solver. A Power Integrity workspace and `cs-analysis`
current engine solve steady-state DC sheet-current distribution on actual net
copper with per-layer density, voltage drop, copper loss and a 2D overlay.
The Switching & EM workspace invokes the installed FastHenry2 on a
user-defined U-loop for port R/L and feeds a lumped series-RLC step model for
overshoot/ringing metrics; coupling and full-wave EM remain unimplemented.
Revision Lab compares the current board with a loaded baseline `.kicad_pcb`
using a structural summary diff, and a Markdown engineering report captures
the session's analyses. The Analyze tab now presents the six target
workspaces while keeping Layers/Parts/Nets/Issues inspection.
The Power workspace includes a component-scoped Datasheet reader that extracts
selectable text from a local PDF through optional Poppler `pdftotext`; this is
reference material and never feeds a solver.
Revision Lab also offers an optional, off-by-default AI assistant that sends
the session report and a review request to a user-configured external command;
its output is advisory only, excluded from reports and never read by a solver.
These are deliberately narrow models with explicit limits; online/provider
datasheet content, general CFD/radiation/airflow/transient thermal, EM and
parasitic analysis are not implemented.

The Phase 1 foundation is usable. It is not a completed product.

## Completed

### Project/import

- Project entry resolution for `.kicad_pro`, `.kicad_pcb`, directories, and CLI
  path arguments.
- Native file dialog, folder dialog, drag/drop, and command-line open.
- Source-located S-expression parser with nested-list and string escape tests.
- KiCad 6+ board import:
  - layer table, stackup, copper ordering, board thickness;
  - `Edge.Cuts` line/arc/rect/circle/poly/curve handling and loop stitching;
  - footprints (`footprint` and legacy `module`);
  - properties, fallback `fp_text`, attributes, sheet path, 3D model refs;
  - pads including shapes, layer wildcard expansion, drill and net;
  - segments and arcs; through/blind/micro vias;
  - zone outlines and filled copper polygons;
  - board/footprint graphical layers;
  - KiCad 10 net names and legacy numeric net tables.
- Structural audit and import findings.
- Project, schematic and BOM file discovery.
- Optional KiCad-schematic netlist export through `kicad-cli`, parsed into a
  provenance-labelled component/net/pin graph. Missing or failing `kicad-cli`
  is reported without blocking board/schematic/BOM import.
- Schematic symbol/property import (`in_bom`, `on_board`, `dnp`, value,
  footprint, MPN, manufacturer, datasheet, LCSC and arbitrary properties).
- BOM import for CSV/TSV and spreadsheets (XLSX/XLSM/XLS/ODS), including
  header/sheet detection and reference-list/range expansion.
- Deterministic fixtures: `fixtures/board_kicad10.kicad_pcb`,
  `fixtures/board_kicad7.kicad_pcb`, `fixtures/bom_demo.xlsx` and
  `fixtures/ltspice_demo.csv` (synthetic).

### User interface

- Dark branded workbench (Inter + JetBrains Mono, OFL).
- Welcome, loading and import-error screens.
- Empty-board state for valid projects with no placed geometry.
- Layer/Parts/Nets/Issues/Analyze navigator:
  - layer visibility by 2D/3D view;
  - component search by reference/value/library/properties;
  - net search and highlight;
  - selectable structural findings.
  - Power, thermal and signal-integrity analysis workspaces.
- Inspector:
  - board overview, dimensions, stackup, statistics, findings and provenance;
  - component identity/placement/nets/pads/3D-model references;
  - pad, track, via, zone, net and layer details.
- Status bar with selection, cursor coordinates, zoom/3D indicator and
  measurement length.
- 2D toolbar: Top/Bottom, Fit, Measure, net-highlight chip.
- 3D toolbar: Board/Layer stack, Iso/Top/Bottom, Fit, net-highlight chip.
- Keyboard shortcuts: Ctrl+O, Ctrl+Shift+O, 1/2, F, M (2D), Esc.
- Toast notifications for non-destructive errors while a document is open.
- Native window title/icon; CLI/startup automation options.

### Rendering

- 2D:
  - board fill with true outline holes/islands;
  - muted copper pours, bright tracks/pads;
  - layer visibility and selection;
  - top/bottom mirrored views;
  - net-highlight dimming and accent rendering;
  - component labels with collision avoidance;
  - scale bar and geometric distance measurement;
  - CPU hit-testing for pads/vias/footprints/tracks;
  - optional thermal heatmap, board-temperature legend, hotspot ring and
    cursor temperature read-out while the thermal result is visible;
  - selection/hover outlines.
- 3D:
  - custom wgpu offscreen render with Depth32Float and x4 MSAA when supported;
  - stylised background, lit PBR-lite materials, two-sided normals;
  - board slab with real cutouts and side walls;
  - top/bottom copper zones, tracks, pads and vias;
  - silkscreen;
  - package envelopes (explicitly marked as estimates);
  - assembled board and exploded layer-stack modes with net highlighting;
  - optional thermal heatmap surface and temperature HUD chip while the thermal
    result is visible;
  - orbit camera (mouse drag, shift/secondary/middle pan, scroll zoom,
    double-click/fit);
  - perspective projection, fitting, camera presets, smooth interpolation;
  - projected overlay selection boxes, labels and axis gizmo;
- 3D clicking for components/pads/vias/tracks and cursor coordinates on the
  visible board surface.

### Analysis (first slice)

- New UI-independent `cs-analysis` crate (`circuitscope-analysis`) containing
  first-party engines, validation tests and no egui/wgpu dependencies.
- Board thermal:
  - steady-state 2D finite-volume conduction in the board plane with
    top/bottom convection and a configurable grid;
  - cell copper coverage from zones, tracks, vias, pads and copper graphics,
    using stackup copper thicknesses and a documented fallback;
  - heat sources distributed by component/pad bounds and cell-overlap area;
  - readiness checks for outline, board thickness, stackup/copper data, grid
    size and power-range limits;
  - 2D and 3D temperature overlays, hotspot marker, temperature read-out,
    source list, result details, warnings and assumptions.
- Signal integrity:
  - selected-net extraction on an outer microstrip layer or inner stripline
    layer;
  - quasi-static zero-thickness microstrip `Z0`, or a centered-stripline
    approximation using total reference separation and thickness-weighted εr;
  - nearest inward copper reference-plane coverage check for microstrip; both
    nearest copper layers above and below with coverage checks for stripline;
  - explicit warnings for asymmetric stripline spacing, partial reference
    coverage and ignored/zero conductor thickness where applicable;
  - ideal lossless transmission-line step response with source/load impedance,
    reflection coefficients and finite-rise-time edges;
  - animated/scrubbable waveform, instantaneous line-voltage strip and
    per-position voltage reads;
  - explicit flags for partial reference-plane coverage, multiple trace widths
    and ignored conductor thickness;
  - first-order attenuation at a user-set frequency/conductivity/loss tangent:
    skin depth, surface resistance, approximate conductor resistance,
    conductor/dielectric/total dB/mm and over-length dB, with every assumption
    retained. Conductivity and tanδ are user inputs, not extracted stackup
    data;
  - symmetric coupled-microstrip even/odd modal estimate for one
    aggressor/victim pair on an outer microstrip layer: nearest parallel edge
    spacing from track geometry, Z0e/Z0o, coupling coefficient, system/common/
    differential impedance, modal εeff and delays. It is microstrip-only,
    equal-width/zero-thickness and **not** a NEXT/FEXT voltage or field-solver
    result.
- Analysis UI:
  - Analyze tab with six named analysis workspaces;
  - selected-part heat source entry, source filtering and conditions;
  - selected-net/layer choice, termination inputs, result metrics, warnings,
    assumptions, interactive waveform playback and an aggressor/victim
    coupling section plus line-loss inputs/readouts;
  - CLI startup options for analysis mode, thermal solve, signal analysis,
    coupled aggressor, baseline/report, datasheet and AI command.
- Guardrails:
  - results are computed from imported geometry, never fabricated or loaded
    from a decorative data set;
  - unsupported geometry and missing inputs produce explicit readiness
    blockers or errors;
  - a reference plane covering less than 50 % of the routed net is blocked;
    partial coverage between 50 % and 99.5 % is reported as an approximate
    result with a warning;
  - neither model is described as DRC, electrical sign-off, CFD or full-wave EM.

### Power project understanding and component losses

- Project understanding:
  - schematic placeable symbols and properties are imported with source file;
  - BOM CSV/TSV/XLSX/XLSM/XLS/ODS rows are imported with column/sheet provenance;
  - board footprints, schematic symbols and BOM rows are merged by reference
    into one component record;
  - identity fields (value, footprint, MPN, manufacturer, datasheet, LCSC,
    generic properties) retain their source and detail, with conflict and
    missing-field warnings;
  - component classes are inferred from reference prefixes, metadata and
    custom properties, with confidence and classification basis;
  - KiCad schematic connectivity is extracted through the optional `kicad-cli`
    netlister and imported as components, nets and pin functions; component
    pin/net connections are attached to the inventory;
  - recognized connectivity-backed topologies currently cover four-switch
    buck-boost and synchronous buck/boost (high/low switches, switch nodes,
    inductors, input/output rails); component-mix hints remain the fallback
    when connectivity is absent or no supported stage is recognized;
  - online datasheet contents and provider lookups are not fetched; a local
    user-selected PDF can be read as reference text in the datasheet reader.
- Operating profiles:
  - five named session profiles; electrical fields start empty and are
    validated for finiteness, sign and duty range;
  - per-profile component loss-entry maps; switching frequency, duty cycle,
    ambient, cooling and operating mode are editable;
  - switching frequency feeds switching-loss terms, voltages/output current or
    power/duty feed the operating-point estimate and ambient feeds the thermal
    apply; cooling/operating-mode text is recorded context;
  - profiles are not persisted to disk yet.
- Component loss models:
  - manual watt value;
  - MOSFET: `Irms²·Rds(on)`, optional `fsw·(Eon+Eoff)` and optional
    gate-drive `Qg·Vgs·fsw`;
  - diode: `Vf·Iavg` and optional reverse-recovery energy;
  - inductor DCR, capacitor ESR and resistor I²R;
  - missing switching/recovery/core data is reported as partial rather than
    assumed zero; negative inputs are rejected;
  - loss entries label their source (manual, model estimate or LTspice
    waveform).
- LTspice waveform import:
  - CSV, TSV and semicolon-separated text exports;
  - automatic time-column detection, numeric validation and strictly
    increasing-time validation;
  - signal metrics (min/max/mean/RMS/duration/samples) and signed average V×I
    by trapezoidal integration;
  - UI signal pickers, file metadata, current RMS, signed-power sign check and
    explicit assignment to the selected component for the active profile.
- Power Analysis UI:
  - automatic inventory summary with board/schematic/BOM source counts and
    MPN/manufacturer/datasheet coverage;
  - topology evidence display with confirmation requirement;
  - component selector (power candidates by default; all components on demand),
    identity/evidence/missing fields/classification basis/additional
    properties;
  - loss-model editor, live estimate breakdown and active-profile loss table;
  - "Apply losses & solve thermal" replaces all board-part powers with the
    active profile's mapped losses, sets ambient, switches to Thermal and
    solves; unmatched configured entries are reported, not silently applied;
  - last-apply report and error display.
- Guardrails:
  - no component ratings, operating currents or missing datasheet values are
    invented;
  - no topology hint is presented as confirmed without schematic connectivity;
  - component-level loss models are first-order and carry completeness/limit
    flags; they are not device sign-off.

### Schematic connectivity, topology and ideal-CCM operating point

- Connectivity:
  - `kicad-cli sch export netlist --format kicadsexpr` is invoked as an
    optional external process; `CIRCUITSCOPE_KICAD_CLI` can override the
    executable;
  - root-schematic resolution prefers the board/project stem, then a single
    schematic or the only schematic not referenced as a sub-sheet;
  - the parsed graph stores components, pins, pin functions/types, net
    classes, net codes, component fields and properties;
  - missing `kicad-cli`, ambiguous roots, annotation warnings and parse errors
    are surfaced without blocking board/schematic/BOM import.
- Topology recognition:
  - MOSFET/IGBT gate/drain/source (or gate/collector/emitter) terminals are
    read from pin functions; complementary high-side source/low-side drain
    nets form legs;
  - inductors connected to legs are used to distinguish four-switch
    buck-boost, synchronous buck and synchronous boost; unresolved direction
    remains an explicit unresolved topology;
  - multiple half-bridges without a bridging inductor remain a labelled
    full-bridge/dual-half-bridge hypothesis;
  - parallel/ambiguous devices and unsupported diode/transformer stages are
    reported rather than silently reduced.
- Operating-point estimation:
  - ideal-CCM equations derive duty, input current, total inverter/inductor
    current, per-switch RMS/average current and the pulsating input/output
    capacitor-bank RMS current;
  - four-switch buck-boost mode is selected from specified Vin/Vout; transition
    mode is rejected;
  - manual duty overrides are preserved with a comparison warning; Pout can
    derive output current, with consistency warnings when both are supplied;
  - parallel main inductors are reported and split equally with an explicit
    assumption;
  - "Fill empty loss-model currents" writes only empty current fields in
    model-estimated entries; manual values, LTspice waveform entries and
    non-zero current overrides are preserved.
- UI/CLI:
  - Power Analysis now shows netlist counts, connectivity-backed topology
    evidence, pin/net connections per component and an operating-point section;
  - CLI can load initial power conditions with `--vin`, `--vout`, `--iout`,
    `--pout`, `--fsw`, `--duty` and select a schematic-only inventory part
    with `--power-component`.

### External 3D thermal (KiTherm)

- New UI-independent `cs-engines` crate hosts external-process adapters.
- KiTherm adapter:
  - probes `kicad-thermal`/`kitherm` (override `CIRCUITSCOPE_KITHERM`) with
    `env --json`; reports version, Gmsh, SPARTA/SciPy, GPU and optional Elmer
    availability, and refuses to run when the engine is not ready;
  - copies the board (and matching `.kicad_pro`) into a private temp directory;
    runs `init`, maps ambient and fixed top/bottom convection boundaries,
    adds per-reference heat sources, runs the `baseline` case with JSON output,
    parses `results.json`/`fem_stats.json`, and discards the temporary mesh;
  - maps only ambient, top/bottom convection and component heat powers; KiTherm
    keeps its own material/mesh/via/package assumptions;
  - returns source temperatures, power balance, energy error, solver/backend,
    mesh counts, tool/solver provenance, assumptions, warnings and timing.
- Thermal panel integration:
  - an explicit Check KiTherm action reports readiness/blockers;
  - the 3D run starts on a background thread, the UI polls for completion and
    discards results whose input request changed while running;
  - the result shows source/body temperatures and clearly separates itself from
    the 2D board-plane result.
  - an in-flight external process cannot yet be cancelled, and raw run
    workspaces are not retained.

### Power Integrity / DC current distribution

- `cs-analysis/src/current.rs`:
  - builds one resistive sheet per copper layer from the selected net's
    tracks, pads, filled zones and vias (netless copper graphics excluded), then
    couples layers through plated via and through-hole-pad barrels;
  - solves the sparse network with Jacobi-preconditioned conjugate gradients
    under explicit prescribed-current terminals; the engine accepts signed,
    balanced multi-terminal injections, while the UI/CLI currently exposes one
    source and one sink;
  - computes terminal voltages, two-terminal voltage drop/resistance,
    equivalent resistance, in-plane per-layer loss, barrel loss, total copper
    loss, per-cell and per-layer current density, maximum in-plane and
    barrel/via density, terminal/layer summaries and solver diagnostics;
  - uses stackup copper thickness and copper-layer z positions (falling back
    to the configured copper thickness/evenly spaced planes when data is
    missing), with explicit warnings, excluded-island counts and assumptions;
  - rejects missing nets, disconnected terminals, unbalanced currents,
    ambiguous pads, invalid stackups and oversized grids/nodes.
- UI/CLI:
  - new Power Integrity (`PI`) simulation mode with net, source/sink pad,
    current, grid, copper-conductivity and via-plating controls;
  - background solver thread with stale-input rejection (no cancellation yet),
    result summary, terminal/layer tables, warnings and assumptions;
  - selectable-layer 2D current-density overlay with current-density legend and
    peak marker; the 3D scene does not render current density yet;
  - CLI options `--analysis pi`, `--current-net`, `--current-source`,
    `--current-sink`, `--current-a`, `--current-grid`, `--solve-current`.
- Limits:
  - DC sheet-current only: no skin/proximity effect, inductance, switching
    transients, temperature dependence or dielectric/component/contact loss;
  - drill holes are not removed from in-plane pad/via copper;
  - current enters at the selected pad-center cell on its topmost copper layer;
    component pins/solder are not modeled;
  - one source/sink pair in the UI/CLI, no cancellation and no 3D density
    overlay.

### Switching & EM workspace

- `cs-analysis::switching`:
  - lumped series R-L-C voltage-step model with zero initial conditions;
  - reports damping ratio, natural/ringing frequency, overshoot, peak voltage
    and settling time; distinguishes underdamped/critically damped/overdamped;
  - analytic unit tests cover all three regimes and invalid inputs.
- `cs-engines::fasthenry`:
  - probes the installed `fasthenry` executable (`CIRCUITSCOPE_FASTHENRY`
    override) through `-h` and records the version;
  - builds a U-shaped rectangular loop deck from user-entered length, width,
    conductor width/thickness, frequency, copper conductivity and filament
    subdivisions; runs FastHenry in a private temporary directory;
  - parses `Zc.mat` (complex port impedance), reports R, X, L = X/(2πf),
    filament count, timing and assumptions. The mm-unit conductivity conversion
    is explicit (S/m → S/mm) and verified against the analytic 25 mm DC
    resistance (0.061577 Ω at 1 MHz for the default loop);
  - FastHenry is invoked externally and is not bundled. Its upstream repository
    has no top-level license file; Nixpkgs treats it as LGPL-2.0-only.
- UI:
  - Switching & EM simulator mode with loop dimensions, conductor geometry,
    frequency/conductivity, FastHenry mesh controls, readiness check and
    background run;
  - RLC fields (nH/Ω/nF/V) with "Use R/L for RLC", calculated metrics and
    assumptions;
  - workspace mode row was made compact/wrapped so Power/Thermal/PI/Switch/SI
    fit in the current sidebar; the planned workspace reorganization still
    applies;
  - the panel explicitly states that FasterCap/openEMS are not integrated and
    that the loop is user-entered.
- Remaining external-engine work:
  - board-copper → FastHenry deck generation (actual tracks/zones/vias,
    component bodies and ports) is not implemented;
  - FasterCap and openEMS are absent from this environment, and FasterCap/Elmer
    were not built from source. Elmer remains optional/absent for KiTherm;
  - NEXT/FEXT and stripline/multi-aggressor coupling and full-wave EM are not
    implemented; the separate first-order microstrip modal estimate is not a
    FastHenry or full-wave result.

### Revision Lab and engineering reports

- `cs-analysis::revision`:
  - builds a canonical `BoardRevision` summary (file/generator metadata,
    stackup, sorted components, net summaries, track/via/zone/finding counts);
  - computes a deterministic 16-hex FNV-1a fingerprint over the structural
    summary (not cryptographic);
  - compares baseline/current revisions and reports added/removed/changed
    components, added/removed/changed nets, stackup changes, metadata changes
    and count changes, with component and net field-level details.
- Revision Lab:
  - current board summary and a baseline `.kicad_pcb` chosen through the file
    dialog (background import) or `--baseline` (synchronous CLI startup);
  - collapsible diff views and explicit summary-level scope;
  - baseline is session-only and is not persisted across app restarts.
- Markdown engineering report (`cs-app::report`):
  - exports the board summary, import findings, component inventory table,
    topology/power-stage evidence, active profile/operating-point estimate,
    loss entries and LTspice metrics, revision diff, built-in thermal,
    KiTherm, DC current, switching/FastHenry/RLC and SI results, plus
    assumptions, warnings and model limitations;
  - unrun analyses are labelled "not run"; no numerical values are invented;
  - CLI `--report <PATH>` writes the report after startup analyses (and
    `--baseline` diff when provided). The UI offers a Markdown export dialog
    from Revision Lab.
  - Markdown is the only export format currently; HTML/PDF/CSV/JSON are not
    implemented.
- Workspace navigation:
  - the Analyze tab now has six named workspaces in a two-column grid:
    Power Analysis, Thermal, Power Integrity, Switching & EM, Signal
    Integrity and Revision Lab;
  - Layers/Parts/Nets/Issues remain the board-inspection tabs.

### Local datasheet reader

- `cs-engines::datasheet`:
  - probes Poppler `pdftotext` via `-v` and reports executable/version;
  - runs `pdftotext -layout -enc UTF-8 -nopgbrk <pdf> -` on a regular file;
  - returns tool/version, source path, extracted character count, elapsed
    time, truncation flag, section-retained text and warnings;
  - missing tool, missing file, nonzero exit and empty/image-only text are
    explicit errors/warnings; OCR is not attempted.
- `cs-app::datasheet_ui`:
  - component-scoped reader in the Power workspace after component details;
  - background extraction from the file dialog, blocking extraction for
    CLI startup; stale/stop/error states are surfaced;
  - inventory datasheet field, path, character counts, version, warnings and
    in-text line search;
  - the UI displays at most 16,000 chars at a time; the retained text is
    capped at 400,000 chars to bound memory.
- CLI `--datasheet <PDF>` loads a local PDF for the selected component (or
  `power_component`/board fallback); the report includes a Datasheet reference
  section with path, tool/version and counts, not the full text.
- Extracted text is reference material only; no solver reads it. Online
  provider lookup, persistent cache, OCR and automatic rating/parameter
  extraction are not implemented.

### Optional AI assistant

- `cs-engines::ai`:
  - runs a user-supplied command (split on whitespace, no shell) with a prompt
    on stdin and captures stdout/stderr;
  - 180-second UI review timeout (adapter takes a timeout parameter), nonzero
    exit and spawn/write/read failures are explicit errors;
  - output is capped at 200,000 bytes of stdout / 64,000 bytes of stderr while
    continuing to drain; stderr tail and truncation warnings are returned.
- Revision Lab assistant:
  - off by default, no provider/model/network client/credentials bundled;
    the user configures a command such as `ollama run llama3.2`;
  - sends the current Markdown report (up to 120,000 chars for transport) and
    the user's review request with an explicit advisory/no-invention
    instruction;
  - displays AI text under a "non-authoritative" label, with command, elapsed
    time, context size, warnings and a display limit of 40,000 chars;
  - output is never exposed to losses, thermal, current, SI, switching,
    revision/report generation or any solver input. The report states that AI
    text is excluded.
- No actual model was available in the validation environment. `ollama` is
  installed but had no local model/server; adapter tests use `cat`, empty
  command, nonzero exit and timeout.

### 3D usability and external tool discovery (2026-12-26)

- `cs-engines::tool::resolve_tool` searches `PATH`, `$XDG_BIN_HOME`,
  `$HOME/.local/bin`, `$HOME/bin` and common system locations, with explicit
  environment overrides preserved. FastHenry, KiTherm and `pdftotext` adapters
  use it, so an app-menu launch no longer depends on `~/.local/bin` being in
  the session PATH.
- Switching & EM probes FastHenry when the workspace opens and enables the
  loop run when it is ready. With `PATH=/usr/bin:/bin`, it found
  `/home/naveenkumar/.local/bin/fasthenry` (FastHenry 3.0.1). The KiTherm
  resolver path was revalidated with a real external run.
- 3D copper ribbons now place a round join/cap disk at every imported track
  vertex and use larger Z separation for board copper, tracks, pads and vias
  to avoid depth-buffer z-fighting. The same per-vertex round join/cap disk is
  now drawn for 2D tracks, including the selection highlight, so split route
  records no longer leave broken corners in the 2D view. The extra green
  highlight halo/glow was removed; net selection still recolours the matching
  net. These are display-only changes; analysis still uses the imported track
  points and lengths.
- 3D brightness was raised twice: shader exposure/ambient/headlight/background
  changes, brighter black/blue/green/FR4 mask colors, and less metallic
  diffuse attenuation. The final pass lifted the B.Cu pour tint, underside
  light and headlight terms so the bottom view is no longer near-black.
- Boards without a stackup mask colour now use a neutral charcoal substrate
  instead of the green default. This removes the green copper-pour clearance
  halo around traces in both 2D and 3D; boards with an explicit mask colour
  keep that colour.
- Navigation now follows CAD conventions: left, middle or right drag performs
  a free screen-space trackball orbit, Shift-drag pans, scroll zooms, and
  double-click fits. Orbit dragging updates the camera directly and can roll
  out of the top/bottom poles; a unit test covers tilting away from the bottom
  view. Middle/right orbit, Shift-middle pan and horizontal drag from the
  bottom view were pointer-verified through the debug build.
- The top bar height/margin was increased and the project block has explicit
  top padding; the project name no longer sits against the window edge.

### Platform/operations

- Background import thread (UI is not blocked by parsing).
- Screenshot QA mode (`--screenshot`) with verifiable PNG output.
- Desktop entry and local install helper (see `packaging/` and `scripts/`).
- App icon and bundled font licences.

## Verified test results

At the time of writing:

```text
cargo test --workspace --locked      # 160 tests
```

Current count after the last additions:

- `cs-core`: 6 tests.
- `cs-kicad` unit tests: 14 (including schematic/BOM/CSV/XLSX and netlist
  export/parser/root resolution); deterministic
  integration tests: 6.
- `cs-analysis`: 63 tests (4 thermal, 14 signal-integrity/geometry, 3 component
  inventory, 3 power-stage recognition, 6 operating-point, 6 operating/loss,
  6 LTspice-waveform, 6 current-distribution, 3 RLC switching-ringing and 4
  revision summary/diff plus 6 coupled-microstrip modal/geometry and 2
  first-order signal-loss cases).
- `cs-engines`: 16 tests (2 KiTherm adapter unit tests, 1 opt-in KiTherm run,
  3 FastHenry adapter/deck/parser tests, 1 opt-in FastHenry loop run, 4
  pdftotext datasheet adapter cases, 3 AI-command adapter cases and 2 shared
  tool-discovery cases).
- `cs-app` library tests: 45 (including current-startup mapping, PI selection/
  request mapping, background current solve, RLC workspace responses, an
  opt-in background FastHenry run, report render/write, Revision Lab baseline
  import and diff, datasheet extraction state, optional-AI review state and
  coupling state/startup and report loss rendering).
- Binary/CLI tests: 11.
- **Total: 160**. Optional external-board, external-power-board,
  external-KiTherm, external-current-board and FastHenry loop tests are
  included; they return early unless the matching environment variable is set.

Tests cover:

- S-expression syntax/escapes/errors/comments;
- layer/stackup/footprint/pad/track/via/zone parsing;
- schematic symbol/property parsing and BOM CSV/TSV/XLSX parsing, reference
  ranges and header/sheet detection;
- KiCad netlist component/net/pin parsing and root-schematic resolution;
- KiCad 10 and legacy net resolution;
- project discovery and malformed-project handling;
- outline stitching/open-chain detection;
- geometry/pad rotation and hit-testing;
- board-with-holes and island triangulation;
- 2D/3D picking, camera ray tests and free-trackball tilt away from the bottom
  pole;
- layer visibility, scene modes and scene generation;
- net highlight and selection state;
- CLI parsing and automation `--select` resolution;
- thermal conduction/analytic balance, convective heat conservation and
  readiness blockers;
- thermal overlay/mode gating and CLI thermal options;
- microstrip and centered-stripline reference examples, stripline extraction
  from a real 4-layer fixture, asymmetric-stripline warning,
  reflection-waveform analytic cases, short-line rejection, stackup extraction
  and partial reference-plane warning;
- coupled-microstrip Hammerstad–Jensen example (u=1, g=0.5, εr=10), real
  coupled-pair fixture import/spacing extraction, same-net and
  unsupported-stripline-pair rejection, report rendering and startup state;
- first-order loss formula check for skin depth/surface resistance and
  microstrip/stripline conductor/dielectric attenuation, zero-loss-tangent and
  missing-thickness/error handling, plus report loss rendering;
- selected-net resolution and app-level signal-analysis wiring;
- component inventory merging/provenance/conflicts, classification confidence,
  duplicate board references, pin/net attachment and topology-hint fallback;
- connectivity-backed four-switch buck-boost and synchronous buck/boost
  recognition;
- ideal-CCM operating-point currents (buck/boost modes, manual duty, output
  power derivation, equal-share parallel inductors, rejected transition mode)
  and the manual/LTspice-preserving current-fill behavior;
- operating-profile validation/presets, MOSFET/diode/passive loss breakdowns
  and partial-result/negative-input handling;
- LTspice CSV/TSV/semicolon parsing, monotonic-time validation, signed power
  and signal metrics, including the synthetic public fixture;
- Power Analysis state, V×I assignment, loss-to-thermal replacement/ambient,
  unmatched-component reporting and Document-level switch-to-Thermal solve;
- CLI parsing for `--analysis power`, `--waveform` and power operating
  conditions/component selection.
- KiTherm adapter boundary/source mapping, duplicate-power aggregation and
  opt-in real engine execution.
- Current-network analytics: straight trace versus
  `R = L/(σwt)` and `J = I/(wt)`, through-via barrel resistance, unbalanced/
  disconnected terminal rejection, terminal-pad listing and opt-in real-board
  execution. App tests cover default pad selection, background solve and CLI
  current flags.
- FastHenry adapter: U-loop deck construction, `Zc.mat` parsing, invalid
  dimensions and the opt-in real loop run.
- RLC switching response: underdamped, critically damped, overdamped and
  invalid-input cases; app-level RLC metric population.
- Revision summary/diff: deterministic fingerprints, identical boards, changed
  component values, moved/removed components and added nets.
- Report rendering: not-run labels, component inventory/table, solved
  thermal/current sections, explicit path write, Revision Lab blocking
  baseline comparison and background baseline import.
- Datasheet adapter: version probe, missing-file rejection, selectable-text
  extraction and character-boundary truncation; app state covers background
  and blocking extraction and report rendering of a loaded reference.
- AI adapter: empty command, prompt-on-stdin/stdout round-trip, nonzero exit
  and timeout; app state covers review-context construction, command failure
  and output presence without analysis mutation.
- Tool discovery: missing-name error and absolute executable path resolution;
  the GUI-like minimal-PATH FastHenry probe was verified in the running
  Switching & EM workspace.

External-board smoke/regression checks (`CIRCUITSCOPE_REFERENCE_PCB`) were run
against:

| Board | Result |
|---|---|
| SGP40-D-R4 | 15 footprints, 35 pads, 80 tracks, 5 vias, 5 nets, 2 layers; 26/35 testable pads within 0.6 mm of a same-net track endpoint/via (74.3 %) |
| sneaky_assistant | 60 footprints, 256 pads, 425 tracks, 57 vias, 67 nets, 4 layers; 155/232 (66.8 %) |
| Chill_vandu | 59 footprints, 206 pads, 433 tracks, 61 vias, 67 nets, 2 layers; 159/176 (90.3 %) |
| 4-switch buck-boost reference | Valid empty placeholder board (0 footprints/layers); imports and reports missing geometry |

The connectivity percentage is a geometry-import regression metric, not a
claim of electrical correctness or simulation accuracy.

### Analysis validation (first slice)

Real-board checks run through the application at this snapshot:

- **Thermal, SGP40-D-R4:** `U1 = 0.5 W`, ambient 25 °C, convection 10 W/m²K
  per side, 0.5 mm grid. Result: 2346 active board cells, board-plane
  temperature 67.28–78.29 °C (average 69.62 °C), 0.5 W applied and 0.5 W
  convective loss, 312 iterations, relative residual 9.91e-10. This is a
  board-plane model; it does not report junction, package or case temperature
  and does not model radiation or airflow.
- **Signal integrity, SGP40-D-R4 /VCC on F.Cu:** extracted line length
  55.68 mm,
  0.500 mm dominant width, 1.510 mm dielectric with εr 4.50, `Z0 = 109.2 Ω`,
  εeff = 3.068, one-way delay 0.325 ns. The nearest reference (B.Cu) covers
  84.1 % of the route, so the result is explicitly flagged as a first-order
  estimate. With the default 3.3 V drive, 50 Ω source, 1 MΩ load and 0.5 ns
  rise time, the ideal lossless step response gives Γsource = −0.372,
  Γload = 1.000, 4.53 V peak and 3.30 V steady state. Coupling, loss and
  eye/crosstalk analysis are not included.
- **Signal integrity, 4-layer fixture In1 stripline:** a 10 mm, 0.2 mm-wide
  In1 track between F.Cu and In2 planes (0.2 mm dielectric above/below,
  0.0175 mm signal copper, εr = 4.3) extracts as `Stripline`, `Z0 = 43.325 Ω`,
  εeff = 4.300, delay 0.0069 ns/mm, with 100% reference coverage. Asymmetric
  spacing is unit-tested and warned about.
- **Coupled microstrip modal estimate:** the Hammerstad–Jensen alumina example
  (u=1, g=0.5, εr=10) gives Z0e = 59.15 Ω, Z0o = 37.09 Ω, εeff,e = 7.284 and
  εeff,o = 5.820. The coupled-pair fixture (VCC victim / AGGR aggressor,
  0.4 mm traces, 0.2 mm parallel edge spacing, 1.51 mm / εr 4.5) extracts
  k = 0.5069 and Z0e/Z0o ≈ 169.93/55.61 Ω. This is a modal estimate; no
  NEXT/FEXT voltage is computed or claimed.
- **First-order signal loss:** at 1 GHz, copper σ = 58 MS/m, tanδ = 0.02 gives
  skin depth 2.0898 µm and surface resistance 0.008250 Ω/sq. The microstrip
  geometry (W = 0.392 mm, h = 0.2 mm, εr = 4.3) yields 0.002733 dB/mm
  conductor and 0.002976 dB/mm dielectric loss; the stripline geometry
  (W = 0.2 mm, b = 0.4175 mm, εr = 4.3) yields 0.006203 and 0.003775 dB/mm.
  These are formula checks of an order-of-magnitude estimate, not a lossy
  transient/eye/field-solver validation.
- **Power project understanding, 4-switch buck-boost schematic plus the
  provided XLSX BOM:** the four populated `.kicad_sch` files yield 168
  schematic components. With the BOM placed alongside the project for the
  test, the inventory contains 208 components, 184 BOM matches, 142 MPNs,
  142 manufacturers and 42 datasheets. It reports a low-confidence
  "Four-switch buck-boost / full-bridge power stage (possible)" hypothesis with
  evidence. The project's `.kicad_pcb` is an empty placeholder, so no
  connectivity or thermal result is claimed.
- **Power UI chain, SGP40-D-R4 plus the synthetic LTspice fixture:** selecting
  C1, loading `fixtures/ltspice_demo.csv`, assigning its 0.215 W average V×I
  and applying the profile switched the workspace to Thermal and solved a
  2346-cell board-plane case with one 0.215 W source: 42.77–49.51 °C, average
  44.19 °C. This validates the UI wiring and loss-to-thermal handoff; the
  synthetic waveform on a capacitor is not a device-accuracy claim.
- **Connectivity, topology and operating point, 4-switch buck-boost:**
  `kicad-cli` 10.0.9 exported 90 nets and 427 pin connections. The recognizer
  identified the Q1/Q2 input leg at `/HS-1`, the Q4/Q3 output leg at `/HS-2`,
  L1/L2 bridging inductors, input `VIN+` and output `VOUT+` as a high-confidence
  "Four-switch buck-boost". With 24 V → 12 V at 5 A, the ideal model gives
  duty 0.5, input current 2.5 A and 5 A total inductor current; a 2.5 A
  equal-share estimate per parallel inductor is explicitly labelled. The empty
  placeholder PCB means no thermal result is claimed.
- **KiTherm 3D thermal, SGP40-D-R4:** the optional adapter ran headless
  KiTherm v0.3.0 with Gmsh 4.15.2, SPARTA 0.3.9 (GPU) and mapped U1 = 0.5 W,
  ambient 25 °C, top/bottom h = 10 W/m²K. It used 25,693 nodes / 108,822
  tetrahedra, reported U1 source/body Tmax 117.76 °C in 9.22 s, and matched
  the 0.5 W power balance. The independent 2D board-plane result for the same
  heat input is 67.28–78.29 °C (average 69.62 °C) — a different model/domain,
  not a contradiction of the KiTherm result.
- **DC current distribution, SGP40-D-R4:** with a 0.25 mm grid and 0.1 A,
  `/VCC` from J2 pad 2 to C1 pad 1 solved 778 active copper nodes; 10.097 mΩ,
  1.010 mV two-terminal drop, 101 µW copper loss and 13.20 A/mm² peak in-plane
  density. `GND` from J2 pad 1 to C1 pad 2 solved 13,471 nodes; 4.374 mΩ,
  437 µV drop, 44 µW total copper loss (14 µW in vertical barrels), 4.94 A/mm²
  peak in-plane density and 3.86 A/mm² peak barrel/via density. The analytic
  straight-trace and through-via tests match `R = L/(σwt)`, `J = I/(wt)` and
  the plated-barrel resistance.
- **FastHenry loop, 10×5 mm U-loop:** FastHenry 3.0.1 with 0.2 mm ×
  0.035 mm copper, 1 MHz, 2×1 filaments returned R = 0.061577 Ω and
  L = 20.753 nH (40 filaments). The 25 mm conductor-loop DC resistance is
  0.061576 Ω, matching the returned R. The adapter records the solver version,
  mesh, units and assumptions.
- **RLC ringing:** 100 nH / 1 Ω / 1 nF / 1 V gives ζ = 0.05, 15.915 MHz
  natural frequency, 85.4468 % overshoot and 1.85447 V peak; critically damped
  (20 Ω) and overdamped (100 Ω) cases have no overshoot. These are analytical
  checks of the lumped model, not hardware validation.
- **Revision Lab and report, SGP40-D-R4 vs fixture baseline:** the structural
  diff reported 13 added components, 0 removed, 2 changed; 4 added nets,
  1 removed, 1 changed; 5 stackup and 8 count changes. The CLI
  `--baseline ... --report ...` path wrote a Markdown report containing the
  board summary, 14-component inventory table, import findings, baseline diff,
  "not run" analysis sections and model limitations. Revision equality,
  component move/value change and added-net cases are unit-tested.
- **Local datasheet, real SGP40 PDF:** `pdftotext` 26.01.0 extracted 53,458
  selectable characters in 0.04 s for the selected U1, and the generated
  report recorded the source path, version, counts and reference-only scope.
  The PDF is read as reference text; no solver consumes it.
- **Optional AI plumbing:** a `cat` provider received the report/request on
  stdin and its stdout appeared as the advisory response; empty command,
  nonzero exit and timeout cases failed explicitly. `ollama` had no local
  model/server, so no actual model output was validated; the app makes no
  network request itself.
- **Tool discovery and 3D usability (2026-12-26):** with a GUI-like
  `PATH=/usr/bin:/bin`, Switching & EM auto-probed and found
  `/home/naveenkumar/.local/bin/fasthenry` (FastHenry 3.0.1) and enabled the
  loop run. KiTherm was revalidated through the shared resolver (U1 source/
  body Tmax 117.80 °C, SPARTA 0.3.9 GPU). Before/after captures confirmed
  continuous copper corners in 2D and 3D, better copper-layer separation,
  neutral charcoal default-mask clearances (no green pour halo), and a bright
  blue B.Cu underside. Navigation was pointer-verified for middle/right
  trackball orbit, Shift-middle pan and horizontal drag tilting away from the
  bottom view. The free-trackball bottom-tilt case is unit-tested. Orbit
  sensitivity and top-bar spacing were increased; display changes are
  visual-only.

Additional verification in the handoff environment:

- `cargo check --workspace --locked` with `RUSTFLAGS="-D warnings"` completed
  cleanly.
- A release build (`scripts/install-local.sh`) containing connectivity/
  topology/operating-point, the optional KiTherm adapter, the DC
  current-distribution/Power Integrity slices and the FastHenry/RLC
  Switching & EM workspace, Revision Lab/report export, local datasheet
  reader, optional AI assistant, stripline SI, coupled-microstrip modal
  analysis, first-order line loss, shared tool discovery and 3D usability
  fixes completed and was installed to `~/.local`.
  `cargo test --workspace --locked` passed all 160
  tests.
- `scripts/install-local.sh` was exercised against a temporary `PREFIX` and
  then into `~/.local`; it installed the binary, icon and desktop entry. The
  desktop entry passes `desktop-file-validate`. The installed launcher uses
  absolute `Exec`/`TryExec` paths (GNOME's session PATH does not include
  `~/.local/bin`), and launching via `gtk-launch` with a minimal PATH succeeded.
  The installed release binary reported version 0.1.0 and completed installed
  `--screenshot` runs for signal integrity (`--analysis signal
  --analyze-signal`) and Power Analysis (`--analysis power --waveform` on the
  synthetic fixture) on the SGP40-D-R4 board, plus a connectivity/topology
  Power Analysis run on the four-switch project with `--vin 24 --vout 12
  --iout 5 --fsw 100000 --power-component Q1`. The new release also completed
  installed `--screenshot` runs for the Thermal panel with the KiTherm engine
  section and Power Integrity overlays for `/VCC` (J2→C1) and `GND` (J2→C1)
  at 0.1 A / 0.25 mm, the Switching & EM workspace, and Revision Lab with the
  fixture baseline, all with exit code 0. The installed binary also wrote an
  end-to-end `--baseline ... --report ...` Markdown report and, with
  `--datasheet`, extracted the real SGP40 PDF for U1 and recorded its
  path/tool/counts in a report. The installed Revision Lab screenshot shows
  the optional AI assistant section off by default; no AI command was run.
  The installed SI workspace also rendered the 4-layer stripline fixture
  (`STRIPLINE`, In1.Cu, 43.325 Ω, 100% reference coverage). The installed
  coupled-pair fixture run selected VCC/AGGR via `--coupling-aggressor`,
  reported 0.200 mm spacing and wrote the modal Z0e/Z0o/k results into the
  report. The installed SI line run also wrote the 100 MHz loss estimate
  (skin depth 6.609 µm, surface resistance 0.00261 Ω/sq, 0.0087 dB over
  16 mm) into the report. With a GUI-like `PATH=/usr/bin:/bin`, the installed
  Switching & EM workspace auto-probed FastHenry and showed READY with
  `/home/naveenkumar/.local/bin/fasthenry` and an enabled loop button. Installed
  2D/3D captures of `chill_vandu` confirmed round track joins in both views,
  neutral charcoal default-mask clearances (no green pour halo), a bright blue
  B.Cu underside, the free-trackball help line and improved project-title
  spacing. A live installed-release test with a slow middle-button drag, and a
  second test dragging horizontally from the bottom preset, both changed the
  rendered 3D view; the debug build also verified right-drag orbit and
  Shift+middle pan, and the bottom-tilt case is unit-tested.
- The release binary was driven through X11/XWayland with `xdotool` to verify
  live pointer/keyboard interactions: 2D/3D switching, Parts tab search typing,
  2D pad selection from the canvas, Measure with two points, and 3D orbit drag.
- The analysis UI was driven with the debug build under X11/XWayland: switching
  Thermal ↔ SI by pointer, scrolling the signal panel, and pressing Play to
  advance the waveform and read-outs.
  Power Analysis was driven in the same way: scrolling the panel, selecting a
  component, importing via `--waveform`, clicking Use V×I, assigning the loss to
  the active profile, clicking Apply losses & solve thermal and observing the
  mode switch plus solved thermal result.
  The new operating-point fill button and connectivity/OP panel controls were
  not pointer-verified in the final pass because synthetic clicks were not
  consistently delivered in the current X11 session; their engine/state logic
  is covered by tests. This remains a manual desktop QA item.
  The remaining untested gestures are listed in
  [docs/VALIDATION.md](docs/VALIDATION.md).
- An isolated Rust stable 1.101.0 toolchain supplied rustfmt 1.12.0 and
  Clippy 0.1.101.
  `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets -- -D warnings` complete cleanly.

## Visual QA

The application was launched in the current session and screenshots were
captured for:

- welcome screen;
- SGP40 board: 2D top, 2D bottom, 3D assembled, 3D selected component,
  3D net highlight, 3D layer stack, 2D selected component, 2D net highlight;
- SGP40 analysis: 2D and 3D thermal heatmaps, Analyze mode switching,
  signal-integrity extraction with a partial reference-plane warning, and the
  waveform after starting playback;
- 4-layer stripline fixture in the Signal Integrity workspace: STRIPLINE badge,
  In1.Cu selection, Z0 43.3 Ω, 100% reference coverage and εr 4.300;
- 2-layer coupled-pair fixture in Signal Integrity: VCC victim and AGGR
  aggressor selected by `--coupling-aggressor`, showing the coupling section
  and 0.200 mm nearest parallel edge spacing (the acceptance was started from
  the CLI path rather than pointer clicks);
- Signal Integrity line-loss inputs/readouts are below the initial 900px
  viewport; formula tests and the installed report validated the loss path
  rather than a visible screenshot.
- Power analysis: four-switch schematic inventory, SGP40 component/provenance
  detail, loss editor, LTspice waveform mapping, V×I assignment and the
  resulting Thermal solve;
- connectivity/topology/operating-point: four-switch netlist summary,
  high-confidence four-switch topology evidence, input/output/switch-node
  identification and 24 V→12 V / 5 A condition fields;
- Thermal panel with KiTherm 3D engine section and the first-party board-plane
  result/heatmap;
- Power Integrity workspace and F.Cu current-density overlay on SGP40 `GND`
  (J2 pad 1 → C1 pad 2, 0.1 A, 0.25 mm grid), showing the result summary,
  terminal/layer tables and current-density legend;
- Switching & EM workspace with the FastHenry U-loop controls, RLC fields and
  engine/readiness notes; after the tool-discovery fix, a GUI-like
  `PATH=/usr/bin:/bin` launch auto-probed `/home/naveenkumar/.local/bin/fasthenry`
  as READY and enabled the loop button. The Run button was not pointer-driven
  in this screenshot; the opt-in engine test covers the solve.
- six-workspace Analyze navigation (Power Analysis, Thermal, Power Integrity,
  Switching & EM, Signal Integrity, Revision Lab) and Revision Lab showing a
  loaded baseline, current summary and a real component/net/stackup diff;
- Revision Lab optional AI assistant section (off by default, empty provider
  command, advisory/no-network note); the command/review were not run in the
  screenshot because no local model was available;
- `chill_vandu` 2D and 3D top/bottom before/after usability captures: brighter
  board/background/mask, round track joins in both views, depth-separated
  copper layers, neutral charcoal default-mask clearances (no green pour
  halo), a bright blue B.Cu underside, the free-trackball help line and the
  increased project-title top padding;
- 4-layer `sneaky_assistant` board: 2D and 3D exploded stack;
- valid empty board;
- bad path error state.

These artifacts are in the git-ignored `screenshots/` directory. They should
not be committed if they contain third-party/proprietary PCB designs. A
synthetic/owned board or a fixture should be used for public screenshots.

Visual QA ran on Mesa llvmpipe (software Vulkan) because no DRM device was
exposed. The custom GPU pipeline, shaders, offscreen target, MSAA and
compositing were exercised; performance on real GPUs is not benchmarked.

## Not implemented

- Native (non-KiCad) schematic netlist extraction; currently connectivity
  requires `kicad-cli`. Automatic recognition of diode-rectified,
  transformer-isolated, parallel-device and multi-stage/ambiguous networks,
  and operating-point transition mode.
- `.kicad_pro` semantic settings (net classes, text variables, design-rule
  overrides) beyond JSON validation and file discovery.
- LCSC/JLCPCB/provider lookups; imported LCSC fields are display-only.
- Datasheet fetching/content parsing, a persistent component database/cache
  and SPICE model handling.
- Rating/datasheet-aware operating-point derivation beyond the current
  user-condition ideal-CCM estimator, and confirmation controls for ambiguous
  topology/rail roles.
- Temperature-dependent loss models, inductor AC/core loss, capacitor
  bias/temperature/ESR-frequency models and MOSFET body-diode/reverse-recovery
  modeling.
- LTspice binary `.raw` import and circuit simulation (text/CSV import is
  implemented).
- General 3D CFD/radiation/airflow/transient thermal analysis and a
  datasheet-grounded junction-temperature model. KiTherm steady-state 3D
  source/package operation is integrated separately; Elmer selection,
  adaptive/airflow experiments, run cancellation and retained workspaces are
  not.
- AC/skin-effect/transient current-density, parasitic-extraction and full-wave
  electromagnetic solvers; the DC sheet-current distribution and one-layer 2D
  current-density overlay are integrated separately.
- Board-copper → FastHenry deck extraction, FasterCap capacitance extraction,
  openEMS integration and aggressor/victim coupling. The FastHenry user U-loop
  adapter, RLC ringing model and Switching & EM panel are integrated
  separately; Elmer is absent/optional for KiTherm.
- NEXT/FEXT crosstalk voltages, stripline/coplanar coupling, surface roughness,
  finite-thickness correction, dispersion, eye diagrams and loss-aware/biased
  SI; inner stripline, a single symmetric microstrip modal coupling estimate
  and a first-order attenuation estimate are integrated.
- Result caches and persistence of profiles/loss entries/analysis runs;
  HTML/PDF/CSV/JSON report formats beyond the Markdown engineering report.
- STEP/VRML/glTF loading.
- Custom-pad exact geometry.
- Saving a reusable project file; the Revision Lab baseline is session-only and
  the comparison is a structural summary, not a full geometry diff.
- Durable recent-file list.
- Plugin/extensibility manager.
- CI workflow and cross-platform installers.

## Known issues / rough edges

1. **Application license undecided.** Cargo says `UNLICENSED`.
2. 3D component envelopes can be large for connectors and are not real models.
3. 2D labels can be hidden by collision avoidance; the Parts tab is complete.
4. 3D layer-stack views are best from an oblique angle; Top/Bottom preset can
   project layers on top of one another by design.
5. Copper pours are muted in assembled views. This is a legibility choice, not
   a solder-mask simulation.
6. The inspector's lower sections require scrolling.
7. File dialogs depend on the XDG desktop portal on Linux; some minimal desktop
   sessions may not support it.
8. No CI, signing or release packaging.
9. The provided 4-switch reference board is an empty placeholder. Its
   schematics and XLSX BOM were used for connectivity, topology, operating-point
   and inventory validation, but no thermal result is possible; thermal
   validation used other boards.
10. The thermal solver is a board-plane model. It reports no junction, package
    or case temperature; temperatures can look high without package/radiation
    paths, and must not be read as safe operating temperatures.
11. Signal integrity uses a zero-thickness microstrip formula or a
    centered-stripline approximation with total reference separation and a
    thickness-weighted average εr, plus an ideal lossless line. Partial
    reference coverage is allowed with a visible warning, so those results
    are explicitly first-order estimates.
12. Stripline extraction assumes a centered strip in a homogeneous dielectric.
    Asymmetric spacing/permittivity is warned about and approximated, not
    field-solved; coplanar coupling, surface roughness, finite-thickness
    correction and dispersion remain absent (a separate first-order
    attenuation estimate is available).
13. The default source/load/rise-time values in the SI panel are illustrative
    inputs; they are not derived from a device model or circuit simulation.
14. Connectivity-backed topology recognition handles complementary MOSFET/IGBT
    four-switch and synchronous buck/boost stages; diode-rectified,
    transformer-isolated, parallel-device and multi-stage networks remain
    component-mix/unresolved cases. The ideal-CCM operating point assumes
    ripple-free currents and does not model four-switch transition mode.
15. Component loss models are first-order and require user/imported data.
    Operating profiles, values and loss entries are session-only, start
    empty, and do not infer currents from component ratings.
16. BOM discovery scans project-root files only. A BOM outside the project
    directory (for example in a reference folder) will not be found, and
    spreadsheet import selects the first sheet with a recognized reference
    header.
17. LTspice import is text/CSV only and currently runs the file dialog/parse on
    the UI thread. Binary `.raw` files and very large waveforms need a future
    background/reader path.
18. KiTherm runs use a temporary board copy and its default mesh/material/via
    model. The UI does not yet cancel an in-flight external process, retain the
    mesh/project workspace for inspection, or select Elmer/adaptive/airflow
    options. KiTherm is GPL-3.0-or-later and SPARTA is AGPL-3.0; they remain
    external tools and are not bundled.
19. The KiTherm source/body temperature is not a datasheet junction
    temperature. Package/die/interface semantics must be matched to the part
    and thermal stack before using it for a design limit.
20. The DC current model does not remove drill holes from in-plane pad/via
    copper, does not include component pins, solder/contact resistance, skin/
    proximity effects, inductance, dielectric loss or thermal feedback. The
    UI/CLI exposes one source and one sink; the background solve cannot be
    cancelled, and only a selectable-layer 2D current-density overlay exists
    (not 3D). Netless copper graphics are excluded.
21. Current-distribution accuracy beyond the analytic straight-trace/via cases
    and internal energy balance has not been validated against an independent
    field solver or measurement. It is not a sign-off current-density tool.
22. FastHenry is integrated only for a user-entered U-shaped loop. Board tracks,
    zones, component bodies, source/load internal geometry and real ports are
    not mapped; no board-derived loop extraction exists. FasterCap and openEMS
    are not installed/integrated, so capacitance, coupling and full-wave EM
    results are unavailable. FastHenry's redistribution license remains
    unresolved upstream; it stays an external unbundled tool.
23. The RLC ringing model is lumped and requires user capacitance; it assumes
    zero initial conditions and does not model the switch, diode/MOSFET
    nonlinearity, parasitic distributions or component frequency dependence.
24. Revision comparison is a structural summary, not a segment-by-segment
    geometry or electrical diff. The FNV-1a fingerprint is not cryptographic;
    the baseline file is session-only and is not persisted across app restarts.
25. Engineering reports are Markdown-only and generated from current session
    state. HTML/PDF/CSV/JSON, report templates, saved profiles/runs and
    re-opening a report project are not implemented. The report is not a
    sign-off document.
26. The datasheet reader extracts selectable text from a local PDF only. OCR,
    network/provider retrieval, persistent caching and automatic rating or
    parameter extraction are not implemented. Extracted text can be incomplete
    or layout-distorted and is never consumed by a solver.
27. The optional AI assistant requires a user-configured external command; no
    model/provider/credentials or network client is bundled. The command runs
    with the user's permissions/environment, receives the session report and
    request on stdin, and its output is advisory only. There is no actual
    model validation here, no cancellation beyond the 180 s timeout, no
    provider-specific endpoint/key management and no guarantee that a
    third-party command follows the prompt rules. AI text is excluded from
    reports and never consumed by a solver.
28. Coupled microstrip is a single symmetric aggressor/victim pair on one
    outer microstrip layer. It uses the nearest nearly-parallel edge spacing
    (5° angle tolerance, ≥0.25 mm overlap), an equal-width average and
    zero-thickness strips; NEXT/FEXT voltages, stripline coupling, multiple
    aggressors, dispersion, vias, nonuniform spacing and field-solver
    validation are not included.
29. The first-order loss estimate uses user-supplied conductivity and
    dielectric loss tangent, a surface-current conductor perimeter
    approximation and standard dielectric attenuation expressions. Surface
    roughness, finite-thickness correction, edge-current concentration,
    dispersion, radiation, solder mask, vias/connectors, lossy transients and
    eye/NEXT/FEXT analysis are not included; it is not a field-solver result.

## Immediate next steps

1. Add formatting/tests/build CI and Fedora release packaging.
2. Complete or formally narrow the STEP/VRML 3D-model milestone.
3. Split project data from workspace UI state in preparation for project files.
4. Continue Phase 2: additional connectivity-backed topologies and
   confirmation controls, datasheet content retrieval, provider adapters and a
   persistent component database/cache; extend operating point beyond ideal CCM
   with ripple/transition/data-sheet-aware models.
5. Persist operating profiles, component evidence and loss entries; move
   LTspice file parsing and remaining solver work to background jobs; evolve
   the adapter contract with cancellation/progress and retain optional
   KiTherm workspaces, then extend to Elmer/sweeps and other external engines.
6. Extend the analysis slice: temperature-dependent losses, package/via thermal
   paths, transient cases, AC/skin-effect and multi-terminal current
   distribution, loss-aware/lossy-transient signal integrity (first-order
   attenuation is integrated), NEXT/FEXT and stripline/multi-aggressor
   coupling, then board-copper FastHenry extraction, FasterCap and openEMS
   adapters.
7. Extend the now-integrated optional AI assistant with datasheet-grounded
   prompts, user-confirmed missing-parameter suggestions and provider setup
   only under the no-numerical-authority rule. Continue online datasheet
   retrieval and validate all AI/user suggestions with visible provenance and
   confirmation. Polish the six workspaces and address remaining
   3D-overlay/cancellation UX gaps.

See [ROADMAP.md](ROADMAP.md) for phase detail and [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md)
for the handoff brief.
