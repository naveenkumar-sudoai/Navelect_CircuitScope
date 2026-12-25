# Navelect CircuitScope — Project Context

> Read this file first, then [ARCHITECTURE.md](ARCHITECTURE.md),
> [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md), and
> [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) before changing the project.
>
> Last updated: 2026-12-25 · version 0.1.0 · **Power-analysis preview**

## 1. What this is

Navelect CircuitScope is a native desktop PCB engineering workspace. Its goal
is to turn an ordinary KiCad project into:

1. an intelligible physical board (2D and 3D),
2. a component and connectivity inventory,
3. explicit readiness checks for engineering analyses, and eventually
4. solver-backed thermal, current/return-path, parasitic and electromagnetic
   studies that are mapped onto the real board geometry.

Publisher: **Navelect**. Tagline: **Design. Analyze. Visualize. Understand.**

The product is intentionally UI-first but **not** results-first: a beautiful
overlay must never imply more physical fidelity than the underlying model has.
AI assistance is optional and off by default: a user-configured external
command may receive the session report, but no model/provider/credentials are
bundled and output is advisory only, never a dependency for core engineering
function.

## 2. Current status (read this before assuming anything exists)

Implemented and verified in 0.1.0:

- Rust workspace with UI-independent core model, KiCad importer, and native
  desktop application.
- KiCad `.kicad_pcb` S-expression import: layer table and stackup, outline and
  cutouts, footprints, pads, tracks and arcs, vias, zones and filled polygons,
  silkscreen and other graphics, 3D model references, component properties and
  net names. Both KiCad 10 name-only nets and older numeric net tables.
- Project resolution for `.kicad_pro`, `.kicad_pcb` or a project folder;
  schematic symbols/properties, CSV/TSV/XLSX BOM data and, when
  `kicad-cli` is available, schematic netlist connectivity are parsed.
- `.kicad_pro` JSON is validated and used for project discovery; its semantic
  settings (net classes, text variables, design-rule overrides, full board
  settings) are not yet surfaced.
- Structural validation and provenance-aware findings.
- Native dark workbench: top bar, layer/part/net/issues navigator, inspector,
  status bar, loading/error states, drag-and-drop import and CLI open.
- 2D canvas with top/bottom views, copper/technical layer visibility, net
  highlight, hit-testing, selection, component labels, scale bar, measurement.
- 3D renderer with offscreen depth testing and MSAA, orbit/pan/zoom presets,
  picking, component selection, assembled-board and exploded-layer-stack modes,
  net highlight, silkscreen, pads/vias, and documented package envelopes.
- First analysis slice in the UI-independent `cs-analysis` crate:
  - steady-state 2D board-plane thermal solver with convection, stackup copper
    coverage, heat sources, readiness checks, warnings and 2D/3D heatmaps;
  - first-order outer-layer microstrip or inner-layer centered-stripline
    signal-integrity extraction (`Z0`/effective εr/delay) and an ideal
    lossless step/reflection waveform with animated playback.
  - symmetric coupled-microstrip even/odd modal estimate for one
    aggressor/victim pair on an outer microstrip layer (nearest parallel edge
    spacing, coupling coefficient, modal εeff/delays); not a NEXT/FEXT voltage.
  - first-order conductor/dielectric attenuation at a user-set
    frequency/conductivity/loss tangent (skin depth, surface resistance,
    dB/mm and over-length), clearly an estimate.
- Power project understanding and loss slice:
  - component inventory merging board footprints, schematic symbols and BOM
    rows with field-level provenance, conflicts, missing fields and
    classification confidence;
  - KiCad schematic netlist extraction with component pin/net connections and
    connectivity-backed recognition of four-switch buck-boost and synchronous
    buck/boost stages; component-mix hints remain the fallback;
  - ideal-CCM operating-point estimates for duty/input/inductor/switch and
    capacitor-bank currents with a conservative empty-field current fill;
  - per-session operating profiles, first-order MOSFET/diode/passive loss
    models, LTspice CSV/TXT waveform import and V×I assignment;
  - Power Analysis workspace and a loss-to-thermal action that replaces board
    powers, sets ambient, switches to Thermal and solves.
- External 3D thermal slice:
  - `cs-engines` adapter probes/installs no tools but can invoke an installed
    KiTherm CLI with Gmsh and its SPARTA/SciPy solver;
  - runs use a private temporary board copy and map current heat powers,
    ambient and top/bottom convection; results expose source Tmax, power
    balance, solver/mesh provenance, warnings and assumptions;
  - the KiTherm section in Thermal runs the job in the background and discards
  stale results; cancellation/workspace retention and Elmer selection remain
  future work.
- Power Integrity / DC current-distribution slice:
  - new `cs-analysis::current` per-layer sheet-current engine on selected-net
    tracks, pads, filled zones and vias, with plated via/pad barrels, signed
    prescribed terminal currents and a sparse CG solve;
  - results cover terminal voltages, two-terminal/equivalent resistance,
    in-plane and barrel copper loss, per-cell/per-layer current density,
    maxima, excluded islands and warnings;
  - new `PI` workspace with net/pad selection, background solve and
    selectable-layer 2D current-density overlay; CLI `--analysis pi` and
    `--current-*` options;
  - limits: DC only, no skin/transient/inductance, drill holes not removed
    in-plane, component pins/solder not modeled, UI/CLI one source+sink, 2D
    overlay only.
- Switching & EM slice:
  - `cs-analysis::switching` lumped series-RLC step metrics (damping,
    ringing, overshoot, peak, settling);
  - `cs-engines::fasthenry` adapter for a user-entered U-shaped rectangular
    loop (length/width/cross-section/frequency), with temporary `Zc.mat`
    parsing and copper-unit conversion;
  - new Switch workspace with engine check/background run, FastHenry R/L and
    RLC inputs/results; current mode selector uses compact wrapped buttons;
  - limits: loop not mapped from board copper; no component bodies/zones;
  FasterCap/openEMS/Elmer not integrated; full-wave EM and coupling beyond
  the separate first-order microstrip modal estimate are absent.
- Revision/report slice:
  - `cs-analysis::revision` canonical board summary + FNV-1a fingerprint +
    component/net/stackup/metadata/count diff;
  - Revision Lab baseline `.kicad_pcb` import (background in UI, blocking in
    CLI startup), diff display and Markdown engineering report export;
  - report includes board/inventory/power/revision/thermal/KiTherm/current/
    switching/SI results with assumptions and explicit "not run" labels;
  - Analyze workspace navigation now uses six full-name workspaces.
- Datasheet reader slice:
  - `cs-engines::datasheet` probes/runs optional Poppler `pdftotext` on
    user-selected local PDFs and reports tool version, counts and warnings;
  - Power workspace component-scoped reader with background UI extraction,
    blocking `--datasheet` startup and searchable reference text;
  - report includes a Datasheet reference section; text is never used by a
    solver, and OCR/provider lookup/cache/automatic ratings remain absent.
- Optional AI assistant slice:
  - `cs-engines::ai` runs a user-configured command with prompt on stdin,
    timeout and bounded stdout/stderr capture; no shell, provider, model,
    credentials or network client is bundled;
  - Revision Lab UI sends the session report + review request on demand and
    labels output advisory; it is excluded from reports and never read by a
    solver;
  - no actual local model was available for validation; plumbing is tested
    with `cat`, empty command, nonzero exit and timeout.
- Native file dialogs, background import jobs, screenshot QA mode.
- External tool discovery and 3D usability:
  - `cs-engines::tool::resolve_tool` searches PATH plus `~/.local/bin`,
    `~/bin`, `XDG_BIN_HOME` and common system locations; FastHenry, KiTherm
    and pdftotext use it, with environment overrides preserved;
  - Switching & EM auto-probes FastHenry and shows READY when installed;
  - 2D tracks and 3D copper ribbons use per-vertex joins/caps; 3D copper layers
    use larger display-only Z separation (analysis geometry unchanged); the
    default board substrate is neutral charcoal (no green pour clearance
    halo), the extra 2D highlight glow is gone, and the B.Cu pour/underside
    brightness was raised;
  - navigation uses a free CAD-style trackball (left/middle/right drag orbits
    with roll, Shift-drag pans, direct camera tracking, wheel zoom);
  - the top bar is taller with project-title padding.
- Unit and integration tests including deterministic fixtures and optional
  external-board connectivity regression tests.

**Not implemented yet** (do not imply otherwise):

- Native non-KiCad netlist extraction and additional power-stage topologies
  (diode-rectified, transformer/isolated, parallel-device, multi-stage) plus
  confirmation controls for ambiguous stage/rail roles.
- LCSC/JLCPCB/manufacturer lookups, online/provider datasheet content,
  persistent part databases/caches and SPICE models; local user-selected PDF
  text extraction is integrated but remains reference-only.
- Circuit simulation, rating/datasheet-aware operating-point derivation beyond
  ideal CCM (including inductor ripple and transition mode) and
  advanced/temperature-dependent loss models.
- General 3D CFD/radiation/airflow/transient thermal, Elmer selection,
  cancellation/workspace retention and datasheet-grounded junction-temperature
  modeling. Optional KiTherm 3D steady-state source/package runs with fixed
  top/bottom convection are integrated; KiTherm is external.
- AC/skin-effect/transient current density, board-copper FastHenry extraction,
  FasterCap capacitance, openEMS, NEXT/FEXT crosstalk, stripline/multi-aggressor
  coupling and three-dimensional current-density rendering; the DC sheet-current engine,
  user-entered FastHenry U-loop/RLC tooling and one-layer 2D overlay are
  integrated.
- Loss-aware/coupled/multi-port signal integrity, crosstalk, eye diagrams and
  field-solver stripline validation; inner-layer stripline is integrated.
- HTML/PDF/CSV/JSON report formats, saved profiles/loss entries/analysis runs
  and result caching; the session Markdown report and Revision Lab are
  integrated.
- STEP/VRML/glTF model loading (component bodies are package envelopes).
- Project-file saving/reopening, durable recent-file management and
  cross-session revision baselines; Revision Lab compares a loaded baseline
  structurally within the session.
- Plugin system, provider-specific AI setup/model validation, Windows/macOS
  verification and installers.

The reference four-switch buck-boost project in the surrounding workspace has
an **empty placeholder `.kicad_pcb`**, but its four `.kicad_sch` files are
populated and were used for component-intelligence validation (168 schematic
components). With its provided XLSX BOM placed alongside the project for the
test, the inventory contains 208 components, 184 BOM matches and 142 MPNs. The
topology is recognized from its 90-net/427-connection KiCad netlist as a
four-switch buck-boost with `VIN+`/`VOUT+` rails. Import/thermal/SI validation
also uses real boards in the workspace (`SGP40-D-R4`,
`sneaky_assistant`, `Chill_vandu`) and deterministic fixtures. Do not invent a
reference board from the schematic.

## 3. Product vision

Import KiCad project → analyze → understand in interactive engineering views.

The complete target experience is:

1. Open/drag in a KiCad project.
2. Read board and schematic relationships, parts and BOM.
3. Identify components and retrieve manufacturer/LCSC data with provenance.
4. Determine analysis readiness and ask only for missing physical inputs.
5. Configure and run validated analysis engines: first-party first-order models
   now, external higher-fidelity solvers later through isolated adapters.
6. Map solver output onto the actual copper/component geometry.
7. Explore 2D/3D thermal, current/return-path, parasitic and EM views.
8. Click any visual result for its numerical basis and provenance.
9. Generate reports distinguishing measurements, datasheet values, calculated
   estimates, numerical solver output and assumptions.
10. Save and reproduce the whole analysis.

That is the product direction. **Phase 1 plus first-order thermal/SI and
power-understanding/loss slices are implemented; the remaining phases are
planned.**

## 4. Architecture at a glance

```text
KiCad files ──► cs-kicad (project resolver + board/schematic/BOM + optional netlist)
                    │
                    ▼
              cs-core Board model ──► validation
                    │
                    ▼
              cs-app Document
                ├── 2D canvas (egui painter, CPU hit-testing)
                ├── 3D scene builder (CPU mesh) ──► wgpu renderer
                ├── navigator + provenance-aware inspector
                └── analysis state ──► cs-analysis
                                           ├── board-plane thermal solver
                                           ├── microstrip/stripline SI
                                           ├── DC current distribution
                                           ├── lumped RLC ringing
                                           ├── revision summary/diff
                                           └── connectivity/topology + losses
                                      cs-engines ──► optional KiTherm 3D thermal,
                                                      FastHenry U-loop,
                                                      pdftotext datasheet text,
                                                      optional AI command
```

Crates:

- **`crates/cs-core`** — `Board`, geometry types, layers, footprints, pads,
  tracks, vias, zones, graphics, stackup, outline, net summaries, findings and
  raw schematic/BOM/netlist inventory types. No UI dependencies.
- **`crates/cs-kicad`** — generic source-located S-expression reader, project
  resolver, board importer, schematic-symbol importer and CSV/TSV/XLSX BOM
  importer, plus optional root-schematic `kicad-cli` netlist extraction. It
  reports unsupported/degenerate constructs instead of silently guessing.
- **`crates/cs-analysis`** — UI-independent, first-party first-order models
  (`thermal`, `signal`), component reconciliation/classification,
  connectivity topology recognition, ideal-CCM operating point, operating
  profiles, loss models, LTspice waveform normalization, readiness/errors,
  result structures and analytic validation tests. It has no egui/wgpu
  dependency.
- **`crates/cs-engines`** — optional external-process adapters. The current
  adapter invokes KiTherm for 3D steady-state thermal runs on a temporary
  board copy and parses its results; no external binaries are bundled.
- **`crates/cs-app`** — application library and binary (`circuitscope`):
  document state, views, renderer, workbench chrome, sidebar, inspector,
  analysis overlays/plots and CLI.

Detailed responsibilities and data flow are in [ARCHITECTURE.md](ARCHITECTURE.md).

### Coordinate conventions — important

- Board model coordinates are **millimetres, Y down**, matching KiCad files.
- Footprint placement uses KiCad's board rotation matrix:
  `x' = x cos a + y sin a`, `y' = -x sin a + y cos a`.
- KiCad 10 stores back-side footprint child coordinates in the mirrored frame;
  do not mirror them again. This was verified against pad-to-copper connectivity
  on three real boards.
- The 3D frame converts board `(x, y)` to `(x, -y)` and centres Z on the board
  mid-plane. 2D and 3D share the same `Board` and triangulations.

## 5. Folder structure

```text
.
├── Cargo.toml / Cargo.lock
├── rust-toolchain.toml
├── crates/
│   ├── cs-core/          domain model + geometry + validation
│   ├── cs-kicad/         S-expression parser + board/schematic/BOM/netlist import
│   ├── cs-analysis/      thermal/SI/current/RLC/revision, topology/operating point and loss engines
│   ├── cs-engines/       optional external-process adapters + shared tool discovery
│   └── cs-app/
│       ├── src/          app, chrome, views, renderers, inspector, sidebar
│       └── assets/       icon + OFL fonts
├── fixtures/             deterministic board, BOM and waveform fixtures
├── docs/                 research, validation, images
├── packaging/            desktop entry
├── scripts/              local install helper
└── screenshots/          local QA artifacts (git-ignored)
```

## 6. Technology decisions

- **Native Rust** (edition 2024, MSRV 1.95) for performance, memory safety and
  cross-platform deployment.
- **eframe/egui 0.38.1** for the immediate-mode workbench and native windowing.
  egui 0.38 uses `App::ui` and the `Panel` API; older tutorials using
  `App::update`, `SidePanel`, or `TopBottomPanel` do not apply.
- **wgpu 30** for the 3D viewport. The 3D scene renders to an offscreen MSAA
  colour target with its own depth buffer, then a tiny fullscreen pipeline
  composites it into egui's pass.
- **glam 0.34** camera maths. Use `glam::camera::rh::view::look_at_mat4` and
  `glam::camera::rh::proj::directx::perspective`; the old inherent
  `Mat4::look_at_rh`/`perspective_rh` helpers are gone.
- **earcutr** for polygon/board-with-holes triangulation (ISC).
- **First-party analysis** in `cs-analysis`: steady-state 2D board-plane
  thermal finite volumes, per-layer DC sheet-current distribution, zero-
  thickness microstrip or centered-stripline plus an ideal lossless transmission line and a
  user-set first-order attenuation estimate, component
  reconciliation/provenance, topology/operating point, operating profiles,
  first-order loss models, lumped RLC ringing, revision summaries and LTspice CSV normalization. Netlist connectivity
  optionally invokes KiCad's `kicad-cli`;
  the first-party physics models and core inspection need no external solver
  binary or network service. Optional higher-fidelity thermal runs go through
  `cs-engines` and an installed KiTherm/Gmsh/solver stack; a user-entered
  FastHenry U-loop adapter is also in `cs-engines`. FasterCap/openEMS,
  NEXT/FEXT/stripline coupling and other 3D/field solvers remain future
  adapters.
- **rfd** for native open dialogs, **image** for PNG screenshots/icon decode.
- Direct S-expression file reading rather than requiring running KiCad or its
  Python IPC API. KiCad 9/10 IPC only talks to a running GUI; headless IPC
  arrives in KiCad 11.

Full comparison and licensing: [TECH_STACK.md](TECH_STACK.md),
[DEPENDENCIES.md](DEPENDENCIES.md), [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md).

## 7. Build, run and test

```bash
# build/check
cargo check --workspace --locked

# run tests (deterministic)
cargo test --workspace --locked

# run a real project
cargo run --release -- /path/to/project.kicad_pro
cargo run --release -- /path/to/board.kicad_pcb --view 3d

# analysis examples
cargo run --release -- board.kicad_pcb --view 2d --panel analysis \
  --select ref:U1 --power U1=0.5 --solve-thermal
cargo run --release -- board.kicad_pcb --view 2d --panel analysis \
  --select net:/VCC --analysis signal --analyze-signal
cargo run --release -- board.kicad_pcb --view 2d --panel analysis \
  --analysis power --select ref:Q1 --waveform ltspice_export.csv

# optional real-board importer regression check
CIRCUITSCOPE_REFERENCE_PCB=/path/to/board.kicad_pcb \
  cargo test -p circuitscope-kicad --test import_boards \
  imports_optional_real_board -- --nocapture

CIRCUITSCOPE_REFERENCE_POWER_BOARD=/path/to/power.kicad_pcb \
  cargo test -p circuitscope-analysis \
  operating_point::tests::optional_reference_four_switch_project_operating_point -- --nocapture

CIRCUITSCOPE_KITHERM_TEST_BOARD=/path/to/board.kicad_pcb \
  cargo test -p circuitscope-engines optional_external_kitherm_run -- --nocapture

CIRCUITSCOPE_CURRENT_TEST_BOARD=/path/to/board.kicad_pcb \
  cargo test -p circuitscope-analysis \
  current::tests::optional_external_current_board -- --nocapture

CIRCUITSCOPE_FASTHENRY_TEST=1 \
  cargo test -p circuitscope-engines fasthenry::tests::optional_external_fasthenry_loop -- --nocapture

# QA frame capture (window still opens, then closes)
cargo run --release -- board.kicad_pcb --view 3d \
  --scene stack --screenshot artifacts/stack.png
```

The development environment used Fedora Linux 44 with Rust stable 1.101.0
(system Cargo 1.100.1 also built and tested the slice). Screenshot
verification ran against Mesa `llvmpipe` software Vulkan because no hardware
DRM device was exposed to the build session; the GPU code path is real but
hardware performance has not been benchmarked.

Verification tooling (`rustfmt` 1.12.0 and Clippy 0.1.101) is installed in an
isolated rustup toolchain because it was not present in the system Rust
installation. `cargo fmt --check`, Clippy with `-D warnings`, and the
160-test workspace suite passed at this snapshot. FastHenry 3.0.1 is installed
at `~/.local/bin/fasthenry` and is found by the app-menu launch through the
shared tool resolver. Poppler `pdftotext` 26.01.0 is installed for
local datasheet text. `ollama` is installed but has no local model/server, so
no actual AI model response was validated. FasterCap, openEMS and Elmer are
absent.

`rfd`'s Linux backend uses the XDG desktop portal. On minimal systems without a
portal, file dialogs can fail; drag-and-drop and the explicit path argument
remain available. Windows/macOS builds are intentionally left for later
verification.

## 8. Known issues and constraints

- 3D bodies are visual estimates, not loaded STEP/VRML geometry. The UI labels
  this in the inspector. Do not use envelope dimensions as mechanical data.
- Custom pads are rendered from an enclosing rectangle approximation.
- Footprint labels may be omitted in 2D when they collide with higher-priority
  labels; the Parts tab remains the complete inventory.
- The 3D layer-stack view depends on an oblique angle. Entering it from the UI
  switches to Iso automatically; a user can still deliberately choose Top and
  then see layers overlap in projection.
- Copper pours are deliberately muted in assembled views so traces and pads
  remain legible. They are shown at full layer colour in the exploded stack.
- The inspector's scroll area is floating/overlay style; lower sections require
  scrolling.
- The first-party thermal solver is a steady-state board-plane model. It
  reports no junction/package/case temperature, radiation, airflow, vertical
  via conduction or transient result. The optional KiTherm adapter provides a
  separate 3D source/package case with its own mesh/materials/solver; its
  temperatures are not a datasheet junction-temperature guarantee.
- Signal integrity is limited to first-order zero-thickness microstrip and
  centered-stripline approximations, an ideal lossless line, a single
  symmetric coupled-microstrip modal estimate and a user-set first-order
  attenuation estimate. Partial reference-plane coverage is allowed with a
  warning (blocked below 50 %); asymmetric stripline spacing/permittivity is
  approximated and warned about.
- The line-loss estimate uses user-supplied conductivity/loss tangent and
  approximate surface-current geometry; roughness, finite thickness,
  dispersion, radiation, lossy transients, NEXT/FEXT and field-solver
  validation are absent.
- The SI source/load/rise-time defaults are illustrative inputs, not extracted
  device or circuit models.
- The DC current model is steady-state sheet conduction on selected-net copper.
  It ignores skin/proximity effects, inductance, switching transients, thermal
  feedback, component pins/solder, and netless copper graphics; drill holes
  are not removed from in-plane pad/via copper. The UI/CLI uses one source and
  one sink, and only a selectable-layer 2D current-density overlay exists.
- FastHenry integration is limited to a user-entered U-loop; board copper,
  zones, component bodies and real ports are not mapped. FasterCap/openEMS are
  absent and no full-wave EM exists; the separate first-order microstrip modal
  coupling estimate is not a NEXT/FEXT voltage. The RLC model is lumped with
  user-supplied capacitance and zero initial conditions. FastHenry's
  redistribution license remains unresolved and it stays external.
- No saved analysis runs or project files. The Markdown report is assembled
  from the current session only; Revision Lab compares a loaded baseline
  structurally within the session and is not a full geometry/electrical diff.
- The datasheet reader extracts selectable text from a local PDF only; OCR,
  provider/network lookup, persistent caching and automatic rating/parameter
  extraction are absent. Extracted text is reference material and never feeds
  a solver.
- Optional AI review runs a user-configured external command with the session
  report; no provider/model/credentials are bundled. Output is advisory,
  excluded from reports and never read by a solver. No actual model was
  validated in this environment, and prompt-injection/provider correctness is
  not guaranteed.
- No CI workflow or signed installers yet.
- Application license is undecided (`UNLICENSED` in Cargo metadata). Font
  licenses and third-party crate licenses are documented; external full-physics
  solver licenses need legal review before bundling.

## 9. Engineering and product guardrails

1. **Never fabricate numerical results.** No fake temperatures, currents,
   fields, parasitic values, accuracy percentages or solver versions.
2. Keep measured, datasheet, calculated, solver and user-assumption values
   visually and structurally distinct.
3. Keep first-party analysis in the UI-independent `cs-analysis` crate. Keep
   external higher-fidelity solvers behind independent adapters; do not
   entangle the UI with a solver binary or its file schema.
4. Analysis runs must record model/solver identity and version where
   applicable, inputs, materials, operating conditions, boundary conditions,
   assumptions, logs and numerical limitations. A small first-order model must
   be labeled as such, not promoted to CFD/EM/sign-off.
5. Validate against analytical cases before claiming support for complex
   boards; compare against measurements where possible.
6. Keep import/UI work usable without AI, API keys or internet access.
7. Update these context files whenever architecture, status or constraints
   change.
8. Do not commit user board files, datasheets or screenshots of proprietary
   designs. The repository test suite uses synthetic fixtures; external board
   tests are opt-in through an environment variable.

## 10. Current priorities (next developer)

1. **Complete Phase 1 residuals**: STEP/VRML (or a narrowed, documented subset)
   component model loading; project persistence/recent files; packaging and
   Fedora verification; CI.
2. **Phase 2**: additional connectivity-backed topologies and confirmation
   controls, LCSC/JLCPCB/manufacturer lookup through provider adapters,
   online datasheet content (local PDF extraction is integrated), local
   component DB/cache and missing-information flow.
3. **Extend analysis**: persist profiles/loss entries, add
   temperature-dependent loss models and transient/package paths; extend the
   now-integrated KiTherm adapter with cancellation, retained workspaces,
   Elmer/sweep selection and validation cases; then board-copper FastHenry
   extraction, NEXT/FEXT and stripline/multi-aggressor coupling, loss-aware
   transient signal integrity (first-order attenuation is integrated) and
   AC/skin-effect current.
4. After that, FasterCap/openEMS adapters, provider-specific AI setup and
   datasheet-grounded prompts, additional report formats
   (HTML/PDF/CSV/JSON), cross-session revision persistence and polish of the
   six workspaces (3D overlay/cancellation/remaining gaps).

## 11. Key reference links

- KiCad board file format:
  <https://dev-docs.kicad.org/en/file-formats/sexpr-pcb/>
- KiCad IPC API limitations:
  <https://dev-docs.kicad.org/en/apis-and-binding/ipc-api/for-addon-developers/>
- KiTherm: <https://github.com/samerps/KiTherm>
- KiPI: <https://github.com/hemalchevli/KiPI>
- KiThermal: <https://github.com/Fanefo/kicad-thermal>
- FastHenry2: <https://github.com/ediloren/FastHenry2>
- FasterCap: <https://github.com/ediloren/FasterCap>
- openEMS: <https://github.com/thliebig/openEMS-Project>
- Palace: <https://github.com/awslabs/palace>
- kicad-em-fdtd prototype: <https://github.com/zrecore/kicad-em-fdtd>

The research date for solver/license observations is 2026-12-24. Re-check
licenses and upstream status before shipping.
