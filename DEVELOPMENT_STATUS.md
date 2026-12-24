# Development Status

**Version:** 0.1.0 (Analysis preview)  
**Status date:** 2026-12-24  
**Primary environment:** Fedora Linux 44, Rust/Cargo 1.100.1, Mesa llvmpipe software Vulkan

## Summary

The repository contains a working native Rust application that imports real
KiCad boards, validates structural data, and lets a user inspect the actual
board interactively in 2D and 3D. A first analysis slice adds an own
steady-state board-plane thermal solver and a first-order microstrip
signal-integrity model. Both are deliberately narrow models with explicit
limits; full 3D thermal/CFD, EM, parasitic and current-density analysis are not
implemented.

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
- Project, schematic and BOM file discovery (schematics/BOMs not parsed yet).
- Deterministic fixtures: `fixtures/board_kicad10.kicad_pcb` and
  `fixtures/board_kicad7.kicad_pcb`.

### User interface

- Dark branded workbench (Inter + JetBrains Mono, OFL).
- Welcome, loading and import-error screens.
- Empty-board state for valid projects with no placed geometry.
- Layer/Parts/Nets/Issues/Analyze navigator:
  - layer visibility by 2D/3D view;
  - component search by reference/value/library/properties;
  - net search and highlight;
  - selectable structural findings.
  - Thermal and signal-integrity analysis workspaces.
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
  - selected-net extraction on an outer copper layer;
  - quasi-static zero-thickness microstrip `Z0`, effective permittivity and
    delay from stackup dielectric thickness/permittivity;
  - nearest inward copper reference-plane coverage check;
  - explicit blocking of unsupported inner-layer stripline;
  - ideal lossless transmission-line step response with source/load impedance,
    reflection coefficients and finite-rise-time edges;
  - animated/scrubbable waveform, instantaneous line-voltage strip and
    per-position voltage reads;
  - explicit flags for partial reference-plane coverage, multiple trace widths
    and ignored conductor thickness.
- Analysis UI:
  - Analyze tab with Thermal/Signal-integrity modes;
  - selected-part heat source entry, source filtering and conditions;
  - selected-net/layer choice, termination inputs, result metrics, warnings,
    assumptions and interactive waveform playback;
  - CLI startup options for analysis mode, thermal solve and signal analysis.
- Guardrails:
  - results are computed from imported geometry, never fabricated or loaded
    from a decorative data set;
  - unsupported geometry and missing inputs produce explicit readiness
    blockers or errors;
  - a reference plane covering less than 50 % of the routed net is blocked;
    partial coverage between 50 % and 99.5 % is reported as an approximate
    result with a warning;
  - neither model is described as DRC, electrical sign-off, CFD or full-wave EM.

### Platform/operations

- Background import thread (UI is not blocked by parsing).
- Screenshot QA mode (`--screenshot`) with verifiable PNG output.
- Desktop entry and local install helper (see `packaging/` and `scripts/`).
- App icon and bundled font licences.

## Verified test results

At the time of writing:

```text
cargo test --workspace --locked      # 53 tests
```

Current count after the last additions:

- `cs-core`: 6 tests.
- `cs-kicad` unit tests: 6; deterministic integration tests: 6.
- `cs-analysis`: 14 tests (4 thermal, 10 signal-integrity/geometry).
- `cs-app` library tests: 16.
- Binary/CLI tests: 5.
- **Total: 53**. The optional external-board integration test is one of those
  tests; it returns early when `CIRCUITSCOPE_REFERENCE_PCB` is not set, then
  asserts imported counts and connectivity when it is set.

Tests cover:

- S-expression syntax/escapes/errors/comments;
- layer/stackup/footprint/pad/track/via/zone parsing;
- KiCad 10 and legacy net resolution;
- project discovery and malformed-project handling;
- outline stitching/open-chain detection;
- geometry/pad rotation and hit-testing;
- board-with-holes and island triangulation;
- 2D/3D picking;
- layer visibility, scene modes and scene generation;
- net highlight and selection state;
- CLI parsing and automation `--select` resolution.
- thermal conduction/analytic balance, convective heat conservation and
  readiness blockers;
- thermal overlay/mode gating and CLI thermal options;
- microstrip reference example, reflection-waveform analytic cases, short-line
  rejection, stackup extraction and partial reference-plane warning;
- selected-net resolution and app-level signal-analysis wiring.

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
  Γload = 1.000, 4.53 V peak and 3.30 V steady state. Inner-layer stripline,
  coupling, loss and eye/crosstalk analysis are not included.

Additional verification in the handoff environment:

- `cargo check --workspace --locked` with `RUSTFLAGS="-D warnings"` completed
  cleanly.
- A final release build (`cargo build --release --locked -p circuitscope`)
  containing the analysis slice completed and was installed to `~/.local`.
- `scripts/install-local.sh` was exercised against a temporary `PREFIX` and
  then into `~/.local`; it installed the binary, icon and desktop entry. The
  desktop entry passes `desktop-file-validate`. The installed launcher uses
  absolute `Exec`/`TryExec` paths (GNOME's session PATH does not include
  `~/.local/bin`), and launching via `gtk-launch` with a minimal PATH succeeded.
  The installed release binary reported version 0.1.0 and completed an
  installed `--screenshot --analysis signal --analyze-signal` run on the
  SGP40-D-R4 board with exit code 0.
- The release binary was driven through X11/XWayland with `xdotool` to verify
  live pointer/keyboard interactions: 2D/3D switching, Parts tab search typing,
  2D pad selection from the canvas, Measure with two points, and 3D orbit drag.
- The analysis UI was driven with the debug build under X11/XWayland: switching
  Thermal ↔ SI by pointer, scrolling the signal panel, and pressing Play to
  advance the waveform and read-outs.
  The remaining untested gestures are listed in
  [docs/VALIDATION.md](docs/VALIDATION.md).
- An isolated Rust 1.100.1 toolchain supplied rustfmt 1.11.0 and Clippy 0.1.100.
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

- .kicad_sch semantic parsing or schematic-derived connectivity.
- `.kicad_pro` semantic settings (net classes, text variables, design-rule
  overrides) beyond JSON validation and file discovery.
- BOM parsing or LCSC/JLCPCB/provider lookups.
- Component/datasheet database, SPICE model handling.
- Operating profiles, topology inference, electrical loss calculation.
- Full 3D thermal/CFD, junction/package/case temperatures, radiation, airflow
  and transient heating.
- Current-density, parasitic-extraction and full-wave electromagnetic solvers.
- Inner-layer stripline, coplanar coupling, conductor-thickness/dispersion/
  loss-aware signal integrity, crosstalk and eye diagrams.
- Result caches, report generation and persistence of analysis runs.
- STEP/VRML/glTF loading.
- Custom-pad exact geometry.
- Saving a reusable project file or viewing revision comparisons.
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
9. The provided 4-switch reference board is empty; real validation used other
   boards.
10. The thermal solver is a board-plane model. It reports no junction, package
    or case temperature; temperatures can look high without package/radiation
    paths, and must not be read as safe operating temperatures.
11. Signal integrity uses a zero-thickness microstrip formula and an ideal
    lossless line. Partial reference coverage is allowed with a visible
    warning, so those results are explicitly first-order estimates.
12. Inner-layer nets cannot currently be analyzed; stripline extraction is
    blocked rather than silently approximated. Nets routed only on inner
    layers have no signal-integrity result in this slice.
13. The default source/load/rise-time values in the SI panel are illustrative
    inputs; they are not derived from a device model or circuit simulation.

## Immediate next steps

1. Add formatting/tests/build CI and Fedora release packaging.
2. Complete or formally narrow the STEP/VRML 3D-model milestone.
3. Split project data from workspace UI state in preparation for project files.
4. Start Phase 2: schematic connectivity and BOM parsing, then provider
   adapters and a reusable component database.
5. Design the operating-profile and solver-adapter contract; run a KiTherm
   feasibility spike with external-process isolation and a validation case.
6. Extend the analysis slice: vertical via/package thermal paths and transient
   cases, then inner-layer stripline and loss-aware signal integrity; add
   current-density and EM only through validated engines.

See [ROADMAP.md](ROADMAP.md) for phase detail and [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md)
for the handoff brief.
