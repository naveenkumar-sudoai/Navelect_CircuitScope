# Navelect CircuitScope

**Design. Analyze. Visualize. Understand.**

A native, local-first, power-electronics-first PCB engineering workspace.
CircuitScope imports an ordinary KiCad project, reads the real board, schematic
and BOM data, and lets you inspect and analyze it in a shared 2D/3D view — with
an architecture built for solver-backed analysis rather than simulated-looking
decoration.

![Navelect CircuitScope welcome screen](docs/images/welcome.png)

> **Power-analysis, current-distribution, switching-loop and revision preview (0.1.0).** Import, structural validation, 2D/3D
> visualisation, board-plane thermal, first-order signal integrity and a power
> project-understanding/loss workflow are implemented. The power slice reads
> schematic symbols and BOM tables (CSV/TSV/XLSX), extracts KiCad schematic
> connectivity through `kicad-cli`, recognizes supported power stages from the
> pin/net graph, estimates ideal-CCM operating currents, computes first-order
> component losses, imports LTspice CSV/TXT waveforms and can feed the
> resulting losses into the thermal solver. A Power Integrity workspace
> computes steady-state DC current distribution, voltage drop and copper loss
> from actual net copper and stackup, with a per-layer current-density overlay.
> A Switching & EM workspace runs FastHenry for a user-defined loop geometry and
> turns its R/L plus a user capacitance into lumped RLC overshoot/ringing
> metrics. A first-order coupled-microstrip modal estimate (even/odd impedance
> and coupling coefficient) is available for one aggressor/victim pair;
> NEXT/FEXT crosstalk, stripline coupling, FasterCap, openEMS and
> board-derived FastHenry extraction are not implemented.
> A Revision Lab compares the current board with a loaded baseline `.kicad_pcb`
> and exports a Markdown engineering report of the session. The Analyze tab is
> organized as Power Analysis, Thermal, Power Integrity, Switching & EM,
> Signal Integrity and Revision Lab while retaining Layers/Parts/Nets/Issues
> inspection.
> A component-scoped Datasheet reader extracts selectable text from a local
> PDF with optional Poppler `pdftotext`; OCR, online provider lookup and
> automatic rating extraction are not implemented.
> An optional AI assistant in Revision Lab sends the session report and a
> review request to a user-configured external command. Output is advisory
> text only, is excluded from the engineering report and is never read by a
> solver; no provider or model is bundled.
> An optional KiTherm adapter can
> run a real 3D Gmsh/SPARTA-or-SciPy board/package thermal case. It is not a
> full circuit simulator, complete datasheet/provider extraction system, CFD/EM suite
> or manufacturing sign-off. Every displayed physical value comes from a
> computed model with visible assumptions and limits.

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
  and hit-testing for footprints, pads, tracks and vias. Tracks receive round
  vertex joins/caps so corners stay continuous across split route records.
- **Interactive 3D** — a real `wgpu` renderer with depth testing and MSAA,
  orbit/pan/zoom, camera presets, click picking, component selection, net
  highlighting, an assembled board view and an exploded layer-stack view.
  Copper display ribbons use round vertex caps plus depth-separated copper
  layers so tracks stay visually continuous instead of breaking at bends or
  z-fighting with planes. Navigation follows CAD conventions: drag,
  middle-drag or right-drag orbits with a free screen-space trackball,
  Shift-drag pans, the wheel zooms and double-click fits; orbit dragging
  drives the camera directly and can roll naturally. Boards without a
  stackup mask color use a neutral charcoal substrate instead of the old
  green default, so copper-pour clearances no longer read as green halos.
- **Board thermal analysis (first slice)** — steady-state 2D finite-volume
  conduction in the board plane with top/bottom convection, stackup copper
  coverage and explicit heat sources. The result is shown as a 2D/3D heatmap
  with hotspot and numeric read-out, readiness blockers, warnings and
  assumptions.
- **Higher-fidelity 3D thermal (optional KiTherm adapter)** — when KiTherm and
  its Gmsh/solver stack are installed, headless KiTherm runs on a private
  temporary board copy with mapped heat powers, ambient and top/bottom
  convection. Results include source temperatures, power balance, energy
  error, tool/solver provenance, warnings and assumptions; the temporary mesh
  is discarded. Elmer is not selected by this adapter.
- **Signal integrity (first slice)** — selected-net microstrip (outer layer) or
  centered-stripline (inner layer) extraction from the board stackup with
  reference-plane coverage checks (`Z0`, effective εr, delay), plus an
  ideal-lossless transmission-line step response with source/load impedances,
  reflections and an animated/scrubbable waveform.
- **Aggressor/victim coupling (first slice)** — select a victim net and an
  aggressor net on one outer microstrip layer; the nearest nearly-parallel
  edge spacing is extracted from track geometry, then Hammerstad–Jensen
  coupled-microstrip even/odd impedances, modal effective εr/delays and the
  coupling coefficient are reported. It is a modal estimate, not a NEXT/FEXT
  voltage, eye diagram, stripline-coupling or field-solver result.
- **First-order line attenuation** — user-set frequency, copper conductivity
  and dielectric loss tangent drive skin-depth/surface-resistance conductor
  attenuation and standard microstrip/stripline dielectric attenuation, with
  dB/mm and over-length results. It is an order-of-magnitude estimate, not a
  lossy transient, eye, roughness or field-solver model.
- **Power project understanding (first slice)** — schematic symbol/property
  import, BOM import for CSV/TSV/XLSX/XLSM/XLS/ODS, reconciliation with board
  footprints and a component inventory with MPN/manufacturer/datasheet/value
  provenance, classification and explicit missing-field reporting. When KiCad's
  `kicad-cli` is available, the schematic netlist is exported and component
  pin/net connections are attached to the inventory. Supported power stages
  are recognized from actual connectivity; component-mix hints remain the
  clearly labelled fallback.
- **Datasheet reader** — from the Power workspace, select a component and open
  a local PDF; optional `pdftotext` extracts selectable text in a background
  job with tool version, character counts, truncation warnings, a source path
  and in-text search. The text is reference material only and is never consumed
  by a solver. Scanned/image-only PDFs return an explicit no-text warning; OCR,
  provider downloads, a persistent datasheet cache and automatic rating
  extraction are not implemented.
- **Optional AI assistant** — Revision Lab can run a user-configured command
  (for example a local model CLI) with the current session report and review
  request on stdin. The run has a timeout, captures stderr/exit failures, and
  labels the returned text as advisory. CircuitScope itself makes no network
  request; no provider or credentials are bundled, and AI output is not
  included in the report or consumed by any numerical model.
- **Connectivity-backed power stages and operating point** — now recognizes
  four-switch buck-boost and synchronous buck/boost stages with their
  high/low-side switches, switch nodes, inductors and input/output rails.
  Ideal-CCM operating-point estimates derive duty, input current, inductor
  current and per-switch RMS/average currents from user conditions; empty
  loss-model current fields can be filled while manual and LTspice entries are
  preserved.
- **Operating profiles and component losses** — reusable profiles for input/
  output conditions, switching frequency, duty cycle, ambient and cooling;
  first-order MOSFET conduction/switching/gate-drive, diode, inductor DCR,
  capacitor ESR and resistor I²R models with breakdown and partial-result
  warnings.
- **Power Integrity / DC current distribution** — a dedicated PI workspace
  solves a per-layer sheet-current network built from the selected net's
  tracks, pads, filled zones and vias. It reports source/sink terminal
  voltages, equivalent resistance, in-plane and barrel copper loss, per-layer
  current-density maxima and a selectable 2D current-density overlay.
- **Switching & EM (FastHenry loop + RLC ringing)** — a new workspace can run
  the installed FastHenry2 executable on a user-defined rectangular U-loop and
  report port resistance/inductance, conductor sizes and mesh provenance. The
  loop R/L can populate a series RLC step model that reports damping ratio,
  ringing frequency, overshoot, peak voltage and settling time. The loop
  geometry is user-entered and is not mapped from board copper; capacitance is
  also user-supplied.
  FastHenry is auto-probed when the workspace opens; the app searches `PATH`
  and common user locations including `~/.local/bin`, so an app-menu launch
  finds a user-installed `fasthenry`.
- **Revision Lab and engineering reports** — load another `.kicad_pcb` as a
  baseline and inspect added/removed/changed components, nets, stackup,
  metadata and counts using a deterministic FNV-1a structural summary
  fingerprint. The Analyze tab is organized into six workspaces (Power
  Analysis, Thermal, Power Integrity, Switching & EM, Signal Integrity,
  Revision Lab) plus the existing Layers/Parts/Nets/Issues inspection.
  The Revision Lab can export a Markdown report containing the board summary,
  component inventory, power/operating context, revision diff and every
  available analysis result with its assumptions/warnings.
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
- **Connectivity scope** — schematic connectivity comes from KiCad's own
  `kicad-cli sch export netlist`; it is unavailable when `kicad-cli` is not
  installed or when a unique root schematic cannot be resolved. Component-mix
  topology hints remain the fallback in that case and require confirmation.
  Datasheet URLs/content are not fetched from networks or provider APIs; a
  user-selected local PDF can be read as reference text, and MPN, manufacturer,
  LCSC and datasheet fields are shown only when present in imported files. A
  persistent cross-project component database/cache is not implemented yet.
- **Datasheet reader scope** — local PDF only, through optional Poppler
  `pdftotext`; no OCR, provider/network lookup, persistent cache or automatic
  rating/parameter extraction. Extracted text is reference material and never
  feeds a numerical solver.
- **AI assistant scope** — optional and off by default. The user supplies a
  command; no provider, model, API key or network client is bundled, and the
  command runs with the user's permissions/environment. Output is advisory,
  excluded from reports and never written into analysis inputs or results. No
  actual model was run in the current validation environment (no local model
  installed); adapter plumbing was tested with `cat` and timeout/failure
  cases. Commands are split on whitespace without a shell.
- **Power-topology scope** — connectivity recognition currently covers
  complementary MOSFET/IGBT four-switch buck-boost and synchronous buck/boost
  stages. Diode-rectified, transformer-isolated, parallel-device and
  multi-stage/ambiguous networks are not automatically reduced; the diagnostic
  explains why. KiCad's annotation warnings are surfaced as findings.
- **BOM scope** — BOM discovery scans project-root files. Spreadsheet input
  imports the first sheet containing a recognized reference header; provider
  lookups and current-price/stock data are not implemented.
- `.kicad_pro` is resolved and JSON-validated, but its semantic project
  settings (net classes, text variables, design-rule overrides) are not yet
  surfaced.
- **Thermal scope** — the built-in solver models steady-state board-plane
  conduction with top/bottom convection. It does not model package, junction
  or case temperatures, radiation, airflow/CFD, vertical via conduction or
  transient heating. The optional KiTherm adapter is a separate 3D
  source/package model with its own mesh, materials, vias and solver; neither
  result is sign-off or a datasheet junction-temperature guarantee.
- **Signal-integrity scope** — first-order outer-layer microstrip (zero
  conductor thickness) and inner-layer centered-stripline (using total
  reference separation and a thickness-weighted average εr) extraction plus an
  ideal lossless step response are implemented. Asymmetric stripline spacing
  and coverage interruptions are approximated and warned about. A symmetric
  coupled-microstrip modal estimate is available for one aggressor/victim pair
  on an outer layer (nearest parallel spacing, equal-width/zero-thickness
  assumptions). A first-order attenuation estimate is available at a
  user-set frequency/conductivity/tanδ. NEXT/FEXT crosstalk, stripline/coplanar
  coupling, surface roughness, finite-thickness correction, dispersion,
  solder mask, branching/stub topology, eye diagrams and full-wave EM
  extraction are not yet implemented.
- **Power-loss scope** — component losses are first-order estimates. MOSFET
  switching loss requires Eon/Eoff and an operating-profile switching
  frequency; gate-drive loss requires gate charge/voltage. Temperature
  dependence, body-diode/reverse-recovery, inductor AC/core loss and
  frequency/temperature-dependent capacitor ESR are not modeled yet. LTspice
  input is text/CSV only (not binary `.raw`), and the tool does not simulate a
  circuit or infer operating currents from component ratings.
- **Operating-profile scope** — the suggested profiles start with empty
  electrical values. Nothing is invented: the user supplies the conditions
  that matter for the board. Switching frequency drives switching-loss terms;
  voltages, output current/power and duty drive the ideal-CCM operating-point
  estimate; ambient drives the thermal apply. Cooling/operating-mode text is
  recorded context and does not yet change convection or circuit topology.
- **Operating-point scope** — the estimator assumes ideal continuous
  conduction, ignores inductor ripple/switching transitions, supports
  four-switch buck-boost in buck or boost mode (not transition mode) and
  synchronous buck/boost, and splits current equally among parallel main
  inductors without DCR/current-sharing data. It never infers missing terminal
  conditions or device parameters.
- **Current-distribution scope** — the Power Integrity model is a steady-state
  DC sheet-current solver. The UI/CLI uses one source and one sink on a
  selected net; the engine request supports balanced signed multi-terminal
  injections but that is not exposed yet. Current enters at the pad-center cell
  on each pad's topmost copper layer. Netless copper graphics, component pins,
  solder/contact resistance, frequency-dependent skin/proximity effects,
  inductance, dielectric loss and thermal feedback are not modeled. Drill
  holes are not removed from in-plane pad/via copper; vertical barrels use the
  configured plating thickness. The 2D view can show one selected-layer
  current-density overlay; the 3D scene does not render current density yet.
- **Switching/EM scope** — FastHenry is invoked as an optional external binary
  for a user-entered rectangular U-loop only. Actual board tracks/zones,
  component bodies and source/component internal paths are not mapped into the
  deck. FasterCap and openEMS are not integrated, so capacitance extraction,
  full-wave EM and coupling beyond the separate first-order microstrip modal
  estimate are not available. The
  RLC step model is lumped, uses zero initial conditions, and requires a
  user-supplied capacitance; it is not a switch/device simulation. FastHenry's
  upstream repository lacks a top-level license file (Nixpkgs treats it as
  LGPL-2.0-only), so it remains an external, unbundled tool.
- **Revision/report scope** — the revision comparison is a summary-level
  structural diff, not a segment-by-segment geometry diff; the FNV-1a
  fingerprint is not cryptographic. The baseline is loaded from a `.kicad_pcb`
  for the session and is not persisted. The report is Markdown only (no
  HTML/PDF/CSV/JSON export yet) and includes only analyses actually run in the
  session. It is not a sign-off document.
- **KiTherm adapter scope** — external KiTherm runs use a temporary copy,
  default KiTherm mesh/material/package settings, mapped powers/ambient/h and
  the installed solver (SPARTA or SciPy through KiTherm). Elmer selection,
  radiation/airflow/transient sweeps, cancellation of an in-flight external
  run and retained run workspaces are not implemented. The temporary mesh is
  discarded after parsing the JSON result.
- Saved projects, HTML/PDF/CSV/JSON report formats, other higher-fidelity
  engines and generic solver orchestration are later phases. See
  [ROADMAP.md](ROADMAP.md).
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

Schematic netlist export is optional and uses an installed `kicad-cli` on
`PATH`; set `CIRCUITSCOPE_KICAD_CLI=/path/to/kicad-cli` to override it. Without
it, board/schematic/BOM import and analysis still work, and the missing
connectivity is reported explicitly.

Optional 3D KiTherm runs use the `kicad-thermal` command on `PATH` or in common
user locations such as `~/.local/bin` (override
with `CIRCUITSCOPE_KITHERM`). KiTherm must find Gmsh and a solver; its own
`env` check is surfaced in the Thermal panel and no run starts unless it reports
ready.

Local PDF datasheet reading uses Poppler's `pdftotext` on `PATH` or in common
user locations (override with
`CIRCUITSCOPE_PDFTOTEXT`). If it is absent, the datasheet reader reports the
missing tool; all other workflows continue to work.

The optional AI assistant runs a command supplied by the user. No provider or
model is bundled. `ollama` is installed in the validation environment, but no
model/server was available, so only command-plumbing behavior was validated;
the application itself makes no network request for assistance.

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
      --analysis <thermal|signal|power|pi|switching|revision>
                             initial simulation mode
      --vin <V>              power-stage input voltage
      --vout <V>             power-stage output voltage
      --iout <A>             power-stage output current
      --pout <W>             power-stage output power (if --iout is absent)
      --fsw <HZ>             switching frequency
      --duty <0..1>          operating-point duty-cycle override
      --power-component <REF>
                             select an inventory part in Power Analysis
      --analyze-signal       run the first-order microstrip/stripline signal analysis
      --waveform <PATH>      load an LTspice CSV/TXT waveform into Power analysis
      --current-net <NET>    select a net for Power Integrity DC analysis
      --current-source <REF:PAD>
                             current-injection terminal
      --current-sink <REF:PAD>
                             current-withdrawal terminal
      --current-a <A>        terminal current (default 1 A)
      --current-grid <MM>    current-distribution grid (default 0.5 mm)
      --solve-current        run the DC current-distribution solver
      --baseline <PATH>      load a baseline .kicad_pcb for Revision Lab
      --report <PATH>        write a Markdown engineering report after startup analyses
      --datasheet <PATH>     load a local PDF datasheet for the selected component
      --coupling-aggressor <NET>
                            analyze coupled microstrip with the selected net as victim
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

# First-order microstrip/stripline step response on a selected net
circuitscope board.kicad_pcb --view 2d --panel analysis --select net:/VCC \
  --analysis signal --analyze-signal

# Power-project inventory, LTspice waveform and loss workflow
circuitscope board.kicad_pcb --view 2d --panel analysis --select ref:Q1 \
  --analysis power --waveform ltspice_export.csv

# DC current distribution with a source/sink boundary condition
circuitscope board.kicad_pcb --view 2d --panel analysis --analysis pi \
  --current-net GND --current-source J2:1 --current-sink C1:2 \
  --current-a 0.1 --current-grid 0.25 --solve-current

# Open the Switching & EM workspace (FastHenry loop + RLC)
circuitscope board.kicad_pcb --view 2d --panel analysis --analysis switching

# Compare a board with a baseline and write the session report
circuitscope board.kicad_pcb --view 2d --panel analysis --analysis revision \
  --baseline previous_revision.kicad_pcb --report board_report.md

# Read a local PDF datasheet for a selected component
circuitscope board.kicad_pcb --view 2d --panel analysis --analysis power \
  --select ref:U1 --datasheet sensor.pdf

# Analyze coupled microstrip between the selected victim and an aggressor
circuitscope board.kicad_pcb --view 2d --panel analysis --analysis signal \
  --select net:VCC --coupling-aggressor AGGR

# Four-switch operating-point estimate (also selects a schematic-only part)
circuitscope board.kicad_pcb --view 2d --panel analysis --analysis power \
  --vin 24 --vout 12 --iout 5 --fsw 100000 --power-component Q1
```

## Architecture in one minute

```text
cs-core      UI-independent board model, units, validation findings
cs-kicad     S-expression reader + board/schematic/BOM import + KiCad netlist extraction
cs-analysis  thermal, SI, DC current, RLC, revision, connectivity/topology, operating-point and loss engines (no UI)
cs-engines   optional external-process adapters (KiTherm 3D thermal, FastHenry loop, pdftotext datasheet, AI command)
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
is now recognized from KiCad's netlist as a four-switch buck-boost (90 nets,
427 pin connections; Q1/Q2 and Q4/Q3 half-bridges, L1/L2 bridging inductors,
input `VIN+`, output `VOUT+`). A 24 V→12 V, 5 A case gives ideal duty 0.5,
input current 2.5 A and 5 A total inductor current. No thermal result is
claimed because the `.kicad_pcb` has no geometry.

Optional higher-fidelity thermal was validated on SGP40-D-R4 with the installed
KiTherm 0.3.0 + Gmsh 4.15.2 + SPARTA 0.3.9 stack. For U1 = 0.5 W, ambient
25 °C and top/bottom convection 10 W/m²K, the adapter run used 25,693 nodes /
108,822 tetrahedra (SPARTA GPU) and reported a 117.76 °C U1 source/body
temperature. The independent 2D board-plane solver reports 67.28–78.29 °C
(average 69.62 °C); those are different models/domains, not two estimates of
the same temperature.

DC current distribution was also exercised on SGP40-D-R4. For `/VCC` from
J2 pad 2 to C1 pad 1 at 0.1 A (0.25 mm grid), the solver reports 778 active
copper nodes, 10.097 mΩ, 1.010 mV drop, 101 µW copper loss and 13.20 A/mm²
peak in-plane density. For `GND` from J2 pad 1 to C1 pad 2 at the same
current/grid, it reports 13,471 nodes, 4.374 mΩ, 437 µV drop, 44 µW loss
(14 µW in vertical barrels), 4.94 A/mm² peak in-plane density and
3.86 A/mm² peak barrel/via density. The analytic straight-trace and
through-via tests check the resistance, loss and current-density equations.

Signal-integrity extraction was validated on the 2-layer fixture (F.Cu
microstrip) and a new 4-layer fixture (In1 stripline between F.Cu and In2).
For W = 0.2 mm, h = 0.2 mm, T = 0.0175 mm, b = 0.4175 mm and εr = 4.3 the
centered-stripline approximation gives 43.325 Ω; asymmetric spacing is
explicitly warned about. The step response remains an ideal lossless model.

Coupled-microstrip modal formulas were checked against the published
Hammerstad–Jensen alumina example (`u = 1`, `g = 0.5`, εr = 10): Z0e = 59.15 Ω,
Z0o = 37.09 Ω, εeff,e = 7.284 and εeff,o = 5.820. The coupled-pair fixture
(VCC victim / AGGR aggressor, 0.4 mm traces, 0.2 mm parallel edge spacing,
1.51 mm / εr 4.5) extracts Z0e = 169.93 Ω, Z0o = 55.61 Ω and coupling
coefficient k = 0.5069. This is a modal estimate only — not NEXT/FEXT voltage,
eye or field-solver validation.

The first-order loss model was checked at 1 GHz for copper (σ = 58 MS/m,
tanδ = 0.02): skin depth 2.09 µm, surface resistance 8.25 mΩ/sq, microstrip
conductor attenuation 0.00273 dB/mm and dielectric attenuation 0.00298 dB/mm;
the stripline comparison gives 0.00620 and 0.00377 dB/mm. These are
order-of-magnitude formulas, not a lossy transient/eye or field-solver
validation.

The FastHenry loop adapter was validated on a 10 × 5 mm U-loop with 0.2 mm ×
0.035 mm copper at 1 MHz (2 width × 1 thickness filaments): it returned
0.061577 Ω and 20.753 nH, with the resistance matching the 25 mm conductor's
analytic DC value. The RLC tests cover underdamped, critically damped and
overdamped cases; e.g. 100 nH / 1 Ω / 1 nF / 1 V gives ζ = 0.05, a 15.92 MHz
natural frequency, 85.45 % overshoot and 1.85447 V peak.

Revision Lab was exercised by loading SGP40-D-R4 as the current board and the
deterministic fixture as the baseline: the report recorded 13 component
additions, 2 changed components, 4 added/1 removed/1 changed nets, stackup and
count changes, and explicit "not run" sections for analyses not executed. The
`--report` CLI path wrote a complete Markdown report from the same session
state. The comparison is structural/summary-level, not a geometry or electrical
sign-off diff.

The local datasheet path was validated against the real SGP40 PDF: `pdftotext`
26.01.0 extracted 53,458 selectable characters in 0.04 s and the report
recorded the source path, tool version, counts and reference-only scope. The
background/blocking state tests use a small fixture PDF and skip cleanly when
`pdftotext` is absent. OCR, network/provider retrieval and automatic rating
extraction are not implemented.

The optional AI command adapter was validated with `cat` as the provider:
the prompt arrived on stdin, stdout became the displayed response, and empty
command, nonzero exit and timeout cases were exercised. `ollama` is installed
but has no local model and no server was started, so no real model response
was validated. The assistant section is visible in the Revision Lab
screenshot; no provider is bundled and no network request is made by
CircuitScope itself.

Tool discovery and 3D usability were revalidated after the last UI pass:
with a GUI-like `PATH=/usr/bin:/bin`, the Switching & EM workspace
auto-detected `/home/naveenkumar/.local/bin/fasthenry` (FastHenry 3.0.1) and
enabled the loop run; the KiTherm path was also revalidated (U1 source/body
Tmax 117.80 °C, SPARTA 0.3.9 GPU). 3D screenshots confirmed joined/capped
copper ribbons, depth-separated copper layers, brighter exposure/backgrounds
and a larger project-title top margin. The second display pass added the same
round vertex joins to 2D tracks, raised 3D exposure/headlight and dark-mask
brightness again, and switched to a CAD-style free trackball orbit; pointer
automation verified middle- and right-button orbit, Shift-middle pan and
horizontal drag tilting away from the bottom view on the debug build. A final
pass removed the extra 2D highlight glow, neutralized the unspecified board
substrate to charcoal, and brightened the B.Cu pour; no green clearance halo
remains on the default-mask board. These display offsets and joins are
visual-only and do not change track lengths, geometry or analysis inputs.

The rotation and back-side placement convention was verified by checking that
imported pad centres land near same-net track endpoints/vias across real
boards: 74.3 %, 66.8 % and 90.3 % of the testable pad centres respectively.
This is intentionally a connectivity regression check, not an accuracy claim
about electrical simulation. See [docs/VALIDATION.md](docs/VALIDATION.md).

```bash
cargo test --workspace --locked

export CIRCUITSCOPE_REFERENCE_PCB=/path/to/board.kicad_pcb
cargo test -p circuitscope-kicad --test import_boards imports_optional_real_board -- --nocapture

export CIRCUITSCOPE_REFERENCE_POWER_BOARD=/path/to/power.kicad_pcb
cargo test -p circuitscope-analysis \
  operating_point::tests::optional_reference_four_switch_project_operating_point -- --nocapture

CIRCUITSCOPE_KITHERM_TEST_BOARD=/path/to/board.kicad_pcb \
  cargo test -p circuitscope-engines optional_external_kitherm_run -- --nocapture

CIRCUITSCOPE_CURRENT_TEST_BOARD=/path/to/board.kicad_pcb \
CIRCUITSCOPE_CURRENT_TEST_NET=/VCC \
CIRCUITSCOPE_CURRENT_TEST_SOURCE_REF=J2 \
CIRCUITSCOPE_CURRENT_TEST_SOURCE_PAD=2 \
CIRCUITSCOPE_CURRENT_TEST_SINK_REF=C1 \
CIRCUITSCOPE_CURRENT_TEST_SINK_PAD=1 \
  cargo test -p circuitscope-analysis \
  current::tests::optional_external_current_board -- --nocapture

CIRCUITSCOPE_FASTHENRY_TEST=1 \
  cargo test -p circuitscope-engines fasthenry::tests::optional_external_fasthenry_loop -- --nocapture
```

At the 0.1.0 snapshot this is **160 tests**, all passing. The suite now covers
analytical thermal balance, microstrip/stripline/reflection and
coupled-microstrip modal, first-order line-loss, shared-tool-discovery and
free-trackball camera cases, schematic and
BOM parsing (CSV/TSV/XLSX), KiCad netlist export/parsing, component
provenance/connectivity, connectivity-backed power-stage recognition,
ideal-CCM operating-point calculations, loss models, LTspice waveform
normalization, analytic and real-board DC current distribution, a real
FastHenry loop extraction, RLC ringing/overshoot analytics, revision summary/
diff and Markdown report generation, local PDF datasheet extraction, optional
AI-command stdin/stdout/timeout handling, a real
headless KiTherm 3D thermal path
and the loss-to-thermal workflow in addition to the foundation tests. With Rust 1.101.0,
`cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` also pass.

## Documentation

- [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md) — mission, current status, handoff
  context, constraints and next priorities.
- [ARCHITECTURE.md](ARCHITECTURE.md) — modules, data flow, coordinate
  conventions, rendering and extension points.
- [AI tutor onboarding prompt](docs/AI_TUTOR_PROMPT.md) — copy-paste prompt for
  another AI to teach CircuitScope use interactively.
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
