# Roadmap

Status legend: **Done**, **Partial**, **Planned**.

The roadmap deliberately keeps visualisation and numerical analysis as separate
milestones. Every analysis phase has an accuracy/validation exit criterion
before it is exposed as a general feature.

## Phase 0 — Research and architecture

**Status: Done (2026-12-24)**

- Researched KiCad board format, IPC/CLI options and recent Rust crates.
- Compared egui/eframe, iced, Slint, Bevy, Tauri and VTK/ParaView for this
  product’s native 2D/3D workbench.
- Researched KiTherm, KiThermal, KiPI, Elmer, Gmsh, FastHenry2, FasterCap,
  openEMS, Palace and kicad-em-fdtd, including license and validation evidence.
- Selected a native egui + custom wgpu path and direct S-expression import.
- Defined the core data model, rendering boundary, solver adapter boundary and
  validation/provenance rules.
- Wrote [docs/research/PHASE_0_FEASIBILITY.md](docs/research/PHASE_0_FEASIBILITY.md).

Exit criterion met: an actionable architecture, explicit trade-offs, known
license constraints and a realistic implementation sequence.

## Phase 1 — Application foundation

**Status: Initial vertical slice Done; remaining polish Partial**

Delivered:

- Rust workspace and modular crates.
- Dark, branded native workbench with project loading, error/loading states and
  drag/drop.
- KiCad project resolution and board import (layers, stackup, outline/cutouts,
  footprints, pads, tracks/arcs, vias, zones/fills, graphics, 3D model refs,
  properties/net names).
- Structural audit with selectable findings.
- 2D renderer with layer control, net highlight, measurement, labels,
  hit-testing and selection.
- wgpu 3D renderer with depth/MSAA, camera controls, picking, selection
  overlays, net highlight, assembled and exploded layer-stack modes.
- Component, pad, track, via, net and layer inspectors with provenance.
- Synthetic importer fixtures, unit tests and external real-board regression
  checks; screenshot QA mode; welcome/error/empty states.

Remaining for a full Phase 1 close-out:

- STEP/VRML (or a documented subset) component model loading in 3D.
- Reusable project sessions/recent files, packaging scripts/desktop entry
  (desktop entry and local install script are provided; release packaging and
  CI are not yet).
- Consume `.kicad_pro` net classes, design settings and text variables.
- Larger-board scene-build off-thread and broader format-regression fixtures.
- Windows/macOS verification.

## Phase 2 — Component intelligence

**Status: Partial — first inventory/provenance slice implemented (2026-12-25)**

Implemented:

- Read placed `.kicad_sch` symbols/properties and BOM CSV/TSV/XLSX data.
- Merge board footprints, schematic symbols and BOM rows by reference, retaining
  source/evidence for identity fields, conflicts and missing fields.
- Reference/metadata-based component classes and confidence; arbitrary
  properties are preserved.
- Optional KiCad `kicad-cli` schematic netlist export and parsed pin/net
  connectivity attached to component records, with root-schematic resolution
  and extraction warnings retained.
- Component-scoped local PDF datasheet reader using optional Poppler
  `pdftotext`, with background extraction, search, tool/version/count
  provenance and a reference-only report section; no OCR or solver input.
- Connectivity-backed recognition of four-switch buck-boost and synchronous
  buck/boost stages (switches, switch nodes, inductors, input/output rails);
  component-mix hints remain a clearly labelled fallback.
- Ideal-CCM operating-point estimates for supported stages, including duty,
  input/inductor current, switch RMS/average currents and edge-capacitor-bank
  RMS, with a conservative empty-field loss-current fill that preserves manual
  and LTspice data.
- First Power Analysis workspace: inventory summary, topology hints, component
  provenance detail, operating profiles, first-order component loss models,
  LTspice CSV waveform import and loss-to-thermal handoff.

Still to do:

- Additional connectivity-backed topologies (diode-rectified,
  transformer-isolated, parallel-device, multi-stage) and confirmation controls
  for ambiguous stages/rail roles; native non-KiCad netlist extraction is not
  implemented.
- Online provider-adapter interface for LCSC/JLCPCB, manufacturer sites,
  local datasheet/model libraries and user files (local user-selected PDF text
  extraction is implemented).
- Exact-part lookup first (MPN/LCSC), confidence/confirmation workflow when
  ambiguous.
- Local reusable component database with cache, source URLs, timestamps and
  per-parameter provenance.
- OCR, provider downloads, persistent datasheet cache and
  datasheet/characteristic extraction candidates; no silently invented values.
- Missing-information panel that asks only for what an analysis needs.
- SPICE model association and file metadata (not electrical simulation yet).
- Offline reuse of previously fetched data, saved component evidence and
  persistence across sessions.

Exit criteria:

- A board’s parts are identified from BOM/board metadata with source and
  confidence visible.
- Offline reopen of the cache works.
- Conflicting values are visible and manually confirmable.
- Tests cover exact-match, alias, conflict and unknown-part paths.

## Phase 3 — Thermal analysis and electrical losses

**Status: Partial — board-plane thermal, optional KiTherm 3D thermal, operating profiles and first-order component losses implemented**

Implemented in this slice:

- own steady-state 2D board-plane finite-volume solver with top/bottom
  convection, stackup copper coverage and component/footprint heat sources;
- readiness/blocker checks, grid controls, selected-part power entry and a
  complete heat-source list;
- 2D/3D thermal overlays, hotspot, numeric summary, warnings and assumptions;
- CLI thermal options, deterministic solver tests and real-board checks.

Implemented since the first thermal slice (2026-12-25):

- per-session operating profiles (nominal/light/full/startup/worst-case names
  with no invented electrical values) and per-profile component loss entries;
- first-order loss models: MOSFET conduction plus optional switching/gate
  drive, diode forward/recovery, inductor DCR, capacitor ESR, resistor I²R and
  manual watt entry, with explicit partial-result warnings;
- ideal-CCM operating-point estimates from user terminal conditions and
  recognized connectivity topology, filling only empty model current fields;
- LTspice text/CSV waveform import, time/signal validation, signal metrics and
  signed average V×I assignment to a selected component;
- active-profile loss table and a loss-to-thermal action that replaces board
  powers, sets ambient, switches to Thermal and solves;
- optional headless KiTherm 3D thermal adapter on a temporary board copy,
  mapping powers/ambient/top/bottom convection and parsing source temperatures,
  power balance, solver/mesh provenance and warnings;
- Power Analysis workspace state/UI and deterministic parsing/model tests.

Still to do:

- Rating/datasheet-aware operating-point derivation beyond ideal CCM
  (inductor ripple, transition mode, additional topologies) and explicit
  confirmation controls for ambiguous topology/rail roles.
- Advanced loss models: temperature-dependent parameters, inductor AC/core
  loss, capacitor bias/frequency effects, MOSFET body-diode/reverse recovery,
  connector/copper losses. Every value must have formula/provenance.
- Solver orchestration: generic adapter contract, cancellation/progress, retained
  run workspaces/logs and reproducible run records. The current KiTherm adapter
  runs on a temporary workspace and cannot cancel an in-flight process.
- Extend the integrated KiTherm adapter with Elmer selection, airflow/adaptive
  mesh options, sweeps and selected workspace retention; record a validated
  solver/version/mesh configuration for each run.
- Map temperatures to components/copper in 3D and 2D; distinguish junction,
  case/package and board surface temperatures.
- Thermal inspector, limits/warnings, hotspots, reports.
- Validation against analytical cases, published cases and measurements; do
  not expose a generic “accurate” claim.

Exit criteria:

- A reproducible thermal run from UI to normalized result for a reference
  board.
- Cancellation/error/retry paths work.
- Analytical and reference-case tests pass within documented tolerances.
- Every displayed thermal value traces to solver, input, assumptions or user
  confirmation.

## Phase 3b — Signal integrity (first-order)

**Status: Partial — first vertical slice implemented**

Implemented:

- selected-net outer-layer microstrip extraction with stackup dielectric
  thickness/permittivity and nearest inward reference-plane coverage checks;
- selected-net inner-layer centered-stripline extraction using nearest copper
  references above/below, total reference separation, thickness-weighted εr,
  asymmetric-spacing warnings and a real 4-layer fixture;
- symmetric coupled-microstrip even/odd modal estimate for one
  aggressor/victim pair on an outer layer, using the nearest nearly-parallel
  edge spacing; Z0e/Z0o, coupling coefficient and modal εeff/delays with a
  coupled-pair fixture and published-example validation;
- user-configured first-order line loss (skin depth, surface resistance,
  conductor/dielectric/total dB/mm and over-length) with a formula test and
  report rendering;
- zero-thickness microstrip `Z0`, effective permittivity, delay and explicit
  unsupported-geometry errors;
- ideal lossless transmission-line step response with source/load impedance,
  reflection coefficients and finite-rise-time edges;
- interactive waveform, instantaneous line-voltage strip, scrubbable playhead
  and numeric reflection/steady/peak results;
- CLI and app-wiring tests, analytic reflection cases, a published microstrip
  regression example and partial-reference warning tests.

Still to do:

- mixed/asymmetric stackup handling beyond the current centered-stripline
  approximation;
- coplanar/stripline/multi-aggressor coupling, surface roughness,
  finite-thickness/edge-current loss correction, conductor thickness, solder
  mask, dispersion, branch/stub topology and frequency-domain S-parameters;
- NEXT/FEXT crosstalk voltages, eye diagrams and any full-wave/EM cross-check;
- device/circuit-derived source/load/rise-time inputs instead of illustrative
  defaults.

## Phase 4 — Current distribution and return paths

**Status: Partial — DC selected-net sheet-current distribution, voltage drop, copper loss and a 2D current-density overlay implemented**

Implemented in this slice:

- per-layer DC resistive sheet built from the selected net's tracks, pads,
  filled zones and vias, with plated via/pad barrels and stackup copper layer
  positions;
- explicit prescribed source/sink terminal currents, balanced multi-terminal
  engine request, Jacobi-preconditioned sparse CG solution, terminal/voltage-drop/
  resistance results, in-plane and barrel loss, per-layer/per-cell density,
  maxima and excluded-island diagnostics;
- Power Integrity workspace with background solve, net/pad selection,
  current/grid/material controls and selectable-layer 2D current-density
  overlay;
- CLI `--analysis pi` and `--current-*`/`--solve-current` options;
- analytical straight-trace and through-via resistance/loss/current-density
  checks plus real SGP40 `/VCC` and multilayer `GND` runs.

Still to do:

- Generate terminal currents from operating profiles/circuit results and expose
  signed multi-terminal boundary conditions in the UI; do not invent current.
- AC/skin/proximity, transient/switching current, temperature-dependent copper,
  component pins/solder, drill-hole removal and 3D current-density rendering.
- Via/barrel current-density tables and bottleneck/loop/return-path
  visualization; animated flow only from calculated fields.
- Validation against an independent field solver, resistor-network reference
  and hardware measurements.

## Phase 5 — Parasitic extraction

**Status: Partial — user-entered FastHenry U-loop R/L adapter implemented; board-copper mapping and FasterCap absent**

Implemented:

- optional FastHenry2 CLI adapter on a private temporary deck, with a
  user-entered U-shaped rectangular loop, copper-unit conversion, port R/X/L
  parsing, filament count, solver version and assumptions;
- Switching & EM workspace with engine readiness/background run, RLC loop
  fields and result display;
- validation of the default U-loop R against analytic DC resistance
  (0.061577 Ω) and L = 20.753 nH.

Still to do:

- conductor-solid extraction from actual board pads/tracks/planes/vias with
  controlled meshing and port definitions; loop/trace geometry mapping back to
  board locations;
- FasterCap capacitance extraction (not installed) and mutual/coupling
  extraction;
- license/distribution review for external binaries; adapters remain isolated;
- validation against analytical stripline/microstrip/loop geometries and
  hardware.

## Phase 6 — Electromagnetic and switching analysis

**Status: Partial — lumped RLC ringing implemented; NEXT/FEXT and stripline/multi-aggressor coupling and full-wave EM not implemented (a first-order microstrip modal estimate is available in the SI workspace)**

Implemented:

- series R-L-C step/overshoot/ringing metrics (damping, natural/ringing
  frequency, overshoot, peak, settling) with zero initial conditions.

Still to do:

- NEXT/FEXT and stripline/multi-aggressor coupling, field overlays and
  frequency-domain sweeps (a first-order microstrip modal estimate is
  integrated in the SI workspace);
- openEMS evaluation/integration and alternative FDTD/FEM candidates; openEMS
  and Palace are candidates, kicad-em-fdtd is a watch item;
- clearly distinguish the DC sheet-current density and quasi-static FastHenry
  extraction from full EMI compliance simulation (already stated in the UI and
  validation docs).

## Phase 7 — Reports and comparisons

**Status: Partial — session Markdown report and structural Revision Lab implemented**

Implemented:

- Revision Lab loads a baseline `.kicad_pcb`, computes canonical board
  summaries and FNV-1a fingerprints, and reports added/removed/changed
  components, nets, stackup, metadata and counts.
- Markdown engineering report covers board summary, findings, component
  inventory table, topology/power-stage evidence, operating profile and
  estimated currents/losses, baseline diff, built-in thermal, KiTherm, DC
  current, switching/FastHenry/RLC, SI, assumptions, warnings and limitations.
  Unrun analyses are labelled explicitly.
- CLI `--analysis revision`, `--baseline <PATH>` and `--report <PATH>`.
- Analyze navigation is reorganized into Power Analysis, Thermal, Power
  Integrity, Switching & EM, Signal Integrity and Revision Lab while retaining
  Layers/Parts/Nets/Issues inspection.

Still to do:

- HTML/PDF/CSV/JSON report formats, reusable report templates and saved
  project/report reopening.
- Segment-level geometry and electrical-result revision diffs; cross-session
  baseline persistence.
- Reproducible run metadata and result caches.

## Phase 8 — Advanced features

**Status: Optional partial — off-by-default AI command assistant implemented; other advanced features planned**

Implemented:

- Optional, user-configured external text-assistance command with the session
  report on stdin, timeout/error handling and an advisory-only label. No
  provider/model/credentials are bundled and AI text never feeds a solver or
  report.

Still to do:

- Provider/model-specific setup and actual model validation, including
  datasheet-grounded prompts and user-confirmed missing-parameter suggestions.
- Plugin/extension manager and documented host API.
- Additional component providers and databases.
- Advanced visualisation, performance optimisation and cross-platform
  installers/signing.

AI must never produce or replace numerical simulation values; the product must
remain fully functional without it.

## Immediate next development queue

1. Add CI (`cargo fmt --check`, tests, Linux build) and release packaging.
2. Add STEP/VRML loading behind a controlled geometry feasibility spike, or
   explicitly narrow the supported format and user expectations.
3. Split project data from workspace UI state before implementing project
   persistence.
4. Continue Phase 2 with additional connectivity-backed topologies, datasheet
   content/provider adapters and a persistent component database/cache.
5. Persist operating profiles and loss entries; evolve the now-integrated
   KiTherm adapter with a generic external-adapter contract, cancellation,
   retained workspaces and Elmer/sweep options.
6. Extend the analysis slice: temperature-dependent loss models, vertical/
   package thermal paths and transient cases; loss-aware/lossy-transient
   signal integrity (first-order attenuation is integrated);
   AC/skin-effect current distribution; board-
   copper FastHenry extraction, NEXT/FEXT and stripline/multi-aggressor
   coupling, and FasterCap/openEMS through validated adapters.
7. Extend the now-integrated optional AI assistant with provider-specific setup
   and actual model validation; add HTML/PDF/CSV/JSON report formats and
   cross-session revision baselines.

## Cross-cutting definition of done

A feature is not done unless:

- its inputs, assumptions and provenance are recorded;
- failure and cancellation are handled;
- it has deterministic tests or an explicit validation case;
- unsupported cases explain why they are unavailable;
- context/architecture/status docs are updated;
- no fabricated numeric output or decorative approximation is presented as an
  engineering result.
