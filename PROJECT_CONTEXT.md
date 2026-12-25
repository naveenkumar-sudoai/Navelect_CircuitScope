# Navelect CircuitScope — Project Context

> Read this file first, then [ARCHITECTURE.md](ARCHITECTURE.md),
> [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md), and
> [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) before changing the project.
>
> Last updated: 2026-12-24 · version 0.1.0 · **Analysis preview**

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
AI is an optional future feature, never a dependency for core engineering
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
  schematic and BOM files are discovered but not yet parsed.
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
  - first-order outer-layer microstrip signal-integrity extraction
    (`Z0`/effective εr/delay) and an ideal lossless step/reflection waveform
    with animated playback.
- Native file dialogs, background import jobs, screenshot QA mode.
- Unit and integration tests including deterministic fixtures and optional
  external-board connectivity regression tests.

**Not implemented yet** (do not imply otherwise):

- Schematic parsing/netlist extraction and electrical topology detection.
- BOM/LCSC/JLCPCB enrichment, part databases, datasheets, SPICE models.
- Operating-condition profiles, electrical loss models and circuit simulation.
- Full 3D thermal/CFD, junction/package/case temperatures, radiation, airflow,
  transient heating and vertical via conduction.
- Current-density, parasitic and full-wave electromagnetic solvers.
- Inner-layer stripline, loss-aware/multi-port signal integrity, crosstalk and
  eye diagrams.
- Report generation, saved analysis runs and result caching.
- STEP/VRML/glTF model loading (component bodies are package envelopes).
- Project-file saving/reopening, durable recent-file management and revision
  comparison.
- Plugin system, report export, AI integration, Windows/macOS verification and
  installers.

The reference four-switch buck-boost project in the surrounding workspace had
an **empty placeholder `.kicad_pcb`** at the time of this milestone. Import was
validated against real boards in the workspace (`SGP40-D-R4`,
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

That is the product direction. **Phase 1 plus a first-order thermal/SI analysis
slice are implemented; the remaining phases are planned.**

## 4. Architecture at a glance

```text
KiCad files ──► cs-kicad (project resolver + S-expression parser)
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
                                           └── first-order microstrip SI
```

Crates:

- **`crates/cs-core`** — `Board`, geometry types, layers, footprints, pads,
  tracks, vias, zones, graphics, stackup, outline, net summaries and findings.
  No UI dependencies.
- **`crates/cs-kicad`** — generic source-located S-expression reader, project
  resolver and board importer. It reports unsupported/degenerate constructs
  instead of silently guessing.
- **`crates/cs-analysis`** — UI-independent, first-party first-order models
  (`thermal`, `signal`), readiness/errors, result structures and analytic
  validation tests. It has no egui/wgpu dependency.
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
│   ├── cs-kicad/         S-expression parser + importer + project discovery
│   ├── cs-analysis/      thermal and first-order signal-integrity engines
│   └── cs-app/
│       ├── src/          app, chrome, views, renderers, inspector, sidebar
│       └── assets/       icon + OFL fonts
├── fixtures/             deterministic KiCad test boards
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
  thermal finite volumes and zero-thickness microstrip plus an ideal lossless
  transmission line. The current slice needs no external solver binary or
  network service; higher-fidelity 3D/CFD/EM solvers remain adapter work.
- **rfd** for native open dialogs, **image** for PNG screenshots/icon decode.
- Direct S-expression file reading rather than requiring running KiCad or its
  Python IPC API. KiCad 9/10 IPC only talks to a running GUI; headless IPC
  arrives in KiCad 11.

Full comparison and licensing: [TECH_STACK.md](TECH_STACK.md),
[DEPENDENCIES.md](DEPENDENCIES.md), [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md).

## 7. Build, run and test

```bash
# build/check
cargo check --workspace

# run tests (deterministic)
cargo test --workspace

# run a real project
cargo run --release -- /path/to/project.kicad_pro
cargo run --release -- /path/to/board.kicad_pcb --view 3d

# analysis examples
cargo run --release -- board.kicad_pcb --view 2d --panel analysis \
  --select ref:U1 --power U1=0.5 --solve-thermal
cargo run --release -- board.kicad_pcb --view 2d --panel analysis \
  --select net:/VCC --analysis signal --analyze-signal

# optional real-board importer regression check
CIRCUITSCOPE_REFERENCE_PCB=/path/to/board.kicad_pcb \
  cargo test -p circuitscope-kicad --test import_boards \
  imports_optional_real_board -- --nocapture

# QA frame capture (window still opens, then closes)
cargo run --release -- board.kicad_pcb --view 3d \
  --scene stack --screenshot artifacts/stack.png
```

The development environment used Fedora Linux 44 with Rust 1.100.1. Screenshot
verification ran against Mesa `llvmpipe` software Vulkan because no hardware
DRM device was exposed to the build session; the GPU code path is real but
hardware performance has not been benchmarked.

Verification tooling (`rustfmt` 1.11.0 and Clippy 0.1.100) was installed in an
isolated rustup toolchain for the handoff because it was not present in the
system Rust installation. `cargo fmt --check`, Clippy with `-D warnings`, and
tests all passed.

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
- The thermal solver is a steady-state board-plane model. It reports no
  junction/package/case temperature, radiation, airflow, vertical via
  conduction or transient result; temperatures can be much higher than a
  package/board stack would really produce.
- Signal integrity is limited to outer-layer, zero-thickness microstrip and an
  ideal lossless line. Partial reference-plane coverage is allowed with a
  warning (blocked below 50 %), and inner-layer stripline is explicitly
  rejected rather than approximated.
- The SI source/load/rise-time defaults are illustrative inputs, not extracted
  device or circuit models.
- No reports, saved analysis runs, project files or revision comparison exist.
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
2. **Phase 2**: schematic/netlist extraction, BOM read, LCSC/JLCPCB and
   manufacturer-part lookup through provider adapters, local component DB,
   provenance/caching, missing-information workflow.
3. **Extend analysis**: vertical via/package thermal paths and transient cases;
   inner-layer stripline and loss-aware signal integrity; then operating
   profiles, electrical loss models and a KiTherm (or equivalent) 3D thermal
   adapter with validation cases.
4. After that, current-density/parasitics/EM adapters and reports.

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
