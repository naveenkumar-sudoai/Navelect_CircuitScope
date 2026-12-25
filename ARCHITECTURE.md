# Architecture

> Status: implemented foundation plus the first first-order analysis and
> power-understanding slices (0.1.0). `cs-analysis` contains the board-plane
> thermal solver, per-layer DC current distribution, first-order
> microstrip/stripline and coupled-microstrip signal integrity, component
> reconciliation/classification, KiCad-netlist topology recognition,
> ideal-CCM operating-point estimation, loss models and LTspice waveform
> normalization plus board revision summaries/diffs. An optional
> `cs-engines` adapter runs real headless KiTherm
> 3D thermal cases via Gmsh and KiTherm's own solver. General CFD/EM and other
> external engines remain planned; a FastHenry U-loop adapter and RLC
> switching-ringing model are integrated. The Analyze tab is organized into
> Power Analysis, Thermal, Power Integrity, Switching & EM, Signal Integrity
> and Revision Lab; Revision Lab can export a Markdown session report. A
> component-scoped local PDF datasheet reader uses optional Poppler
> `pdftotext` for reference text only. An optional, off-by-default AI assistant
> runs a user-configured external command on the session report; its output is
> advisory only and never read by a solver. Last reviewed 2026-12-25.

## 1. System overview

CircuitScope is a native Rust desktop application. The engineering model is
independent of the UI, so import, validation and later solver adapters can be
tested without starting a window.

```text
                 .kicad_pcb / .kicad_pro / folder / drop
                                  │
                                  ▼
  ┌────────────────────────── cs-kicad ───────────────────────────┐
  │ project discovery → S-expression reader → typed board import  │
  │ outline stitching, layer expansion, net resolution, limits    │
  └──────────────────────────────┬────────────────────────────────┘
                                 │ Board
                                 ▼
  ┌────────────────────────── cs-core ────────────────────────────┐
  │ Board, Footprint, Pad, Track, Via, Zone, Graphic, Stackup,    │
  │ BoardOutline, NetSummary, Geometry, Finding                   │
  │ structural audit · serialisable data model                    │
  └──────────────────────────────┬────────────────────────────────┘
                                 │
                                 ├──────────────► cs-analysis
                                 │               thermal + microstrip/stripline/coupled SI + DC current
                                 │               + connectivity/topology/loss/RLC/revision engines
                                 │               (no UI, first-party models)
                                 │
                                 ├──────────────► cs-engines
                                 │               optional external-process adapters
                                 │               (KiTherm 3D, FastHenry loop, pdftotext, AI command)
                                 │
                                 ▼
  ┌────────────────────────── cs-app ─────────────────────────────┐
  │ Document: project + layer state + selection + 2D/3D cameras   │
  │      ├── View2D  ← egui painter, CPU hit-testing              │
  │      ├── scene   ← CPU mesh builder (board/copper/silk/bodies) │
  │      ├── View3D + renderer3d ← wgpu offscreen MSAA + depth    │
  │      ├── sidebar (Layers/Parts/Nets/Issues/Analyze)           │
  │      ├── analysis state / overlays / waveform                 │
  │      └── inspector (provenance-aware item details)            │
  └───────────────────────────────────────────────────────────────┘
```

No network or AI provider is required. Core inspection and first-party
analysis need no external process; optional connectivity uses KiCad's
`kicad-cli`, optional higher-fidelity 3D thermal uses KiTherm, and the
Switching & EM loop tool uses an installed FastHenry2.

## 2. Crate map

### `crates/cs-core`

UI-independent data. Public modules:

- `geometry` — `Point` (millimetres, Y down), `Rect`, arc reconstruction
  (`arc_through_points`), point-in-polygon, area/bounds helpers.
- `board` — `Board` and all physical entities. Also `Board::rebuild_derived`,
  which computes net summaries and statistics after import.
- `validation` — `Finding`, `Severity`, `ItemRef`, `audit_board`.
- `project` — `LoadedProject` (resolved files + `Board`) and file summary.
- `schematic` — raw schematic symbol/property inventory.
- `bom` — raw BOM tables (columns, rows, parsed references, source sheet).
- `netlist` — parsed KiCad schematic connectivity: components, nets, pins and
  connection helpers.

Design constraints:

- No egui/wgpu dependencies.
- Serialisable with `serde` for the future reusable project file.
- Physical file values are retained; imported values are not silently replaced
  by defaults. Where a display fallback is needed (for example thickness in the
  3D view) the UI must label it as a fallback.

Key model conventions:

- Board coordinates: `f64` millimetres, X right, Y down (KiCad convention).
- `Point::rotate_kicad_degrees` implements `x'=x cos a + y sin a`,
  `y'=-x sin a + y cos a`.
- Back-side footprint child coordinates are used as stored, without a second
  mirror. This was empirically checked against pad-to-track connectivity in
  three real boards.
- Graphics arcs/circles are sampled during import because the model is a
  rendering/analysis geometry layer, not a reconstructed KiCad library.
- Tracks keep both source endpoints/midpoint and a sampled centreline plus
  geometric length.
- Zone outlines and `filled_polygon` copper are distinct. A zone outline
  without fill data is never rendered as copper.
- `StackupLayer` preserves thickness/material/epsilon/loss tangent and whether
  it is copper, dielectric, mask, paste, silk or other.

### `crates/cs-kicad`

- `sexpr` — a general, source-located S-expression parser. It does not use
  regexes for board structure. Unknown nodes remain representable to callers;
  malformed files return file/line/column diagnostics.
- `importer` — project resolution and the typed importer.
- `schematic` — KiCad schematic symbol/property import (references, values,
  footprints, MPN/manufacturer/datasheet/LCSC and arbitrary properties).
- `bom` — CSV/TSV/XLSX BOM import with header detection, sheet selection and
  designator-list/range expansion.
- `netlist` — resolves a root schematic, invokes optional
  `kicad-cli sch export netlist` (`CIRCUITSCOPE_KICAD_CLI` override), parses
  the S-expression netlist and reports tool/annotation warnings.
- `outline` — reconstructs `Edge.Cuts` loops by stitching line/arc/polygon
  segments with quantised endpoint matching and reports open chains.

Import pipeline:

1. Resolve directory/project/board; discover schematics and BOM-like files.
2. Read and parse the S-expression tree.
3. Read header and layers.
4. Read stackup and derive physical copper order/thickness fallback.
5. Read legacy net table, board graphics, segments/arcs, vias, zones and
   footprints.
6. Reconstruct board outline from all `Edge.Cuts` graphics (including
   footprint-level ones).
7. Rebuild net summaries and statistics.
8. Run the structural audit and append import-specific findings.
9. Resolve optional `.kicad_pro` JSON for validity only; add missing-file
   findings without blocking board import.
10. Parse discovered schematic files and BOM files into raw inventories.
    Schematic/BOM parse failures become warnings/findings and never block the
    board import.
11. When a unique root schematic and `kicad-cli` are available, export and
    parse schematic connectivity. Extraction failures become findings and do
    not block the board import.

Explicitly supported/reported:

- KiCad 10 net names (`(net "GND")`) and legacy numeric net tables
  (`(net 1)` / `(net 1 "GND")`).
- `footprint` and legacy `module` nodes.
- Pad kinds/shapes, layer wildcards (`*.Cu`, `*.Mask`), drill circles/ovals,
  round-rect ratio, net assignment.
- Segment and arc tracks, through/blind/micro via spans.
- Zone outlines and filled polygons across single or multiple layers.
- Footprint properties and fallback `fp_text` reference/value.
- Schematic placed symbols, properties, `in_bom`/`on_board`/`dnp` flags.
- BOM columns/rows for CSV, TSV and spreadsheets; designator ranges such as
  `R1-R3` are expanded.
- Schematic netlist components/nets/pins, pin functions and types; annotations
  and extraction warnings are retained.
- 3D model references (path, offset, scale, rotate) without tessellation.
- Curves are sampled; unsupported constructs are reported rather than causing
  the whole board to fail.

Limitations recorded in findings/UI:

- Custom pads use an enclosing rectangle for rendering.
- Footprint-embedded zones are skipped.
- Copper board graphics are displayed but have no net association in the
  imported model.
- Numeric net codes not found in a legacy table are reported as unresolved.
- Zone fills not present in a refilled file are reported.
- Schematic net connectivity and full logical circuit extraction are not
  done natively; the current implementation depends on KiCad's own netlister
  and reports when that is unavailable.

### `crates/cs-analysis`

UI-independent analysis engines and their validation tests. The crate depends
on `cs-core`, `csv`, `serde` and `thiserror`; it has no egui/wgpu dependency.
The current slice contains:

- `thermal` — steady-state 2D finite-volume board-plane conduction with
  top/bottom convection. It builds a per-cell copper-coverage field from
  zones, tracks, vias, pads and copper graphics, averages thickness-weighted
  in-plane conductivity, distributes heat sources over component
  fabrication/footprint bounds by
  cell overlap and solves a sparse matrix with Jacobi-preconditioned
  conjugate gradients. Exposes `ThermalSettings`, `ThermalAssessment`,
  `ThermalResult` and explicit readiness/error types.
- `current` — per-layer DC sheet-current network for one selected net. It
  rasterizes the net's tracks, pads, filled zones and vias into sheet
  conductance, adds plated via/pad barrel resistance from the stackup, applies
  prescribed terminal currents and solves for node voltages with a
  Jacobi-preconditioned sparse Laplacian. Exposes `CurrentRequest`,
  `CurrentSettings`, `CurrentResult`, `CurrentError`, terminal-pad discovery
  and explicit analytic/readiness limits.
- `switching` — lumped series R-L-C voltage-step metrics (damping ratio,
  natural/ringing frequency, overshoot, peak and settling time), with explicit
  zero-initial-condition and lumped-model assumptions. It consumes loop R/L
  from FastHenry or user inputs and requires a user-supplied capacitance.
- `revision` — canonical structural `BoardRevision` summaries, FNV-1a
  fingerprints (not cryptographic), and baseline/current diffs for components,
  nets, stackup, metadata and counts. It is a summary-level, not a full
  geometry or electrical diff.
- `signal` — selected-net outer-layer microstrip or inner-layer centered
  stripline extraction from the stackup dielectric thickness/permittivity,
  reference-layer coverage checks, the classic zero-thickness microstrip
  equations or the IPC/NI centered-stripline approximation. A lossless ideal
  transmission line is then simulated in the time domain for a
  finite-rise step, source/load reflection coefficients and sampled
  source/load waveforms. Exposes `SignalLine`, `Termination`, `StepResponse`
  and `SignalError`. A separate first-order attenuation estimator uses
  skin-depth/surface resistance and standard dielectric-loss expressions at a
  user-set frequency/conductivity/tanδ; it is not a lossy transient or
  field-solver model.
- `coupling` — symmetric coupled-microstrip even/odd modal analysis using the
  Hammerstad–Jensen static formulas. Extracts the nearest nearly-parallel
  aggressor/victim edge spacing from track geometry on one outer microstrip
  layer and reports Z0e/Z0o, coupling coefficient, system/common/differential
  impedance and modal εeff/delays. It is not a NEXT/FEXT voltage, stripline
  coupling, multi-aggressor or field-solver model.
- `components` — reconciles board footprints, schematic symbols and BOM rows
  by reference. It records provenance for identity fields, flags conflicts and
  missing fields, classifies components from reference/metadata heuristics and
  emits topology hypotheses. Topology is based on component mix and metadata,
  not schematic connectivity; every hypothesis requires confirmation and
  carries evidence and confidence.
- `power_stage` — recognizes supported non-isolated power stages from
  component pin/net connectivity: complementary high/low switch legs,
  inductors at switch nodes, four-switch buck-boost and synchronous
  buck/boost. Unsupported or ambiguous networks remain explicit.
- `operating_point` — ideal-CCM current/duty estimates from a recognized stage
  and user terminal conditions, plus a conservative current-fill operation
  that only writes empty model-estimated loss fields and preserves manual or
  LTspice entries.
- `power` — operating profiles, first-order component loss models, and LTspice
  CSV/TXT waveform import with trapezoidal mean/RMS/signed-average-V×I
  metrics. Loss application replaces board-part thermal powers and ambient
  from one explicitly selected profile.

The crate returns structured results and explanations; `cs-app` owns the
analysis workspace state, overlays, waveform playback and loss editor.
Unsupported models (junction/case thermal paths, CFD/radiation, lossy lines,
NEXT/FEXT, stripline/multi-aggressor coupling, schematic net extraction,
provider datasheet content extraction) are rejected or documented rather than
silently
approximated.

### `crates/cs-engines`

UI-independent adapters for optional external processes. They contain no
physics of their own:

- `tool` — resolves external executables from `PATH`, `$XDG_BIN_HOME`,
  `$HOME/.local/bin`, `$HOME/bin` and common system locations while preserving
  explicit environment overrides. This keeps app-menu launches (which may have
  a narrower PATH than a terminal) usable.
- `kitherm` — probes `kicad-thermal`/`kitherm` through `env --json`, creates a
  private temporary copy of the board, initializes KiTherm, maps ambient and
  fixed top/bottom convection, adds per-reference heat sources, runs the
  baseline case, and parses `results.json`/`fem_stats.json` into
  `KithermResult` with tool/solver/mesh provenance, source temperatures and
  warnings. Temporary meshes are discarded.
- `fasthenry` — probes the installed `fasthenry` executable, builds a
  U-shaped rectangular loop deck from user dimensions/cross-section and parses
  `Zc.mat` for port R/X/L. It does not yet map actual board copper or
  component bodies into a deck.
- `datasheet` — probes Poppler `pdftotext` and extracts selectable text from a
  user-selected local PDF with version, counts and truncation warnings. No
  OCR, provider lookup or automatic rating extraction; returned text is
  reference material and is not read by any computational engine.
- `ai` — runs a user-configured external text-assistance command (split on
  whitespace, no shell) with a prompt on stdin and bounded capture/timeout.
  No provider, model, credentials or network client is bundled; output is
  advisory text and is never read by an analysis engine.

External binaries and their licenses are not bundled. Missing tools, solver
setup problems and process failures become explicit errors; the adapter never
pretends a simulation ran. Elmer selection, cancellation and retained run
workspaces are future work.

### `crates/cs-app`

Application modules:

| Module | Responsibility |
|---|---|
| `app.rs` | eframe application, load/dialog jobs, top/status chrome, keyboard shortcuts, screenshot mode, selection spec resolution |
| `document.rs` | Open project workspace state: layer visibility, selection, net highlight, measurement, cameras, cached render data, current GPU scene |
| `analysis.rs` | Six-workspace Analyze navigation, thermal readiness and solve dispatch, overlay gating, KiTherm/FastHenry background state, power/current/switching/revision/datasheet/assistant state ownership and report-export/AI-review dispatch |
| `pi_ui.rs` | Power Integrity workspace: net/pad selection, current/grid/material controls, background DC solve, stale-result handling, result/terminal/layer tables and overlay-layer controls |
| `switching_ui.rs` | Switching & EM workspace: FastHenry U-loop controls/readiness/background solve, RLC overshoot inputs/results and explicit coupling/EM gaps |
| `revision_ui.rs` | Revision Lab: current summary, baseline `.kicad_pcb` import (background UI/blocking CLI), structural diff views and Markdown report request |
| `datasheet_ui.rs` | Component-scoped local PDF datasheet reader: background/blocking pdftotext extraction, searchable reference text and explicit extraction/tool provenance |
| `assistant_ui.rs` | Off-by-default optional AI command controls, report-context review dispatch, timeout/error display and advisory output labeling |
| `report.rs` | Markdown engineering report renderer and explicit-path export for the current session |
| `signal_ui.rs` | Selected-net signal state, microstrip/stripline extraction dispatch, result panel, waveform playback/plots, aggressor/victim modal coupling, first-order loss inputs/readouts and impedance-input formatting |
| `power_ui.rs` | Power project-summary/netlist counts, connectivity-backed topology evidence, component/provenance/pin-net inspection, operating profiles/operating-point estimate, loss editor/table, LTspice import/assignment, loss-to-thermal dispatch |
| `polygon.rs` | Polygon cleaning, earcutr triangulation with holes/islands, board render cache |
| `shapes.rs` | Backwards-compatible re-export of `cs-core::pad_geometry` for 2D/3D pads |
| `view2d.rs` | 2D camera, painting with round track vertex joins/caps, layer composition, labels, thermal heatmap, selected-layer current-density overlay/legend, picking, measurement, 2D selection |
| `view3d.rs` | Free CAD-style trackball camera (left/middle/right-drag orbit with roll, Shift-drag pan, direct camera tracking), picking, selection overlay, labels, HUD, axis gizmo |
| `scene.rs` | CPU scene mesh: board slab/sides, copper pours/tracks/pads/vias with display-only join/offset geometry, silk, component envelopes, layer stack, thermal overlay mesh |
| `renderer3d.rs` + `.wgsl` | wgpu offscreen target, MSAA, depth, shaders, egui callback compositing |
| `sidebar.rs` | Layers/Parts/Nets/Issues/Analyze navigator |
| `inspector.rs` | Read-only board/component/pad/track/via/zone/net/layer inspector actions |
| `chrome.rs` | Welcome, toolbar, drop overlay, welcome art |
| `theme.rs`, `widgets.rs` | Colours, fonts, style, reusable controls |
| `workspace.rs` | View mode / navigator tab enums |

## 3. Document and state flow

`CircuitScopeApp` owns:

- optional `Document`,
- current `ViewMode` (2D/3D),
- navigator tab and search string,
- background import/dialog receivers,
- screenshot state and toast.

`Document` owns:

- `LoadedProject`,
- `Vec<LayerView>` with separate 2D and 3D visibility flags,
- `BoardRenderData` (triangulated board outline and zone fills),
- selection/hover/net highlight and measurement state,
- `View2D` and `View3D` camera state,
- `AnalysisState` (thermal settings/powers/result, SI/coupling state and the active
  analysis mode, component inventory, operating profiles and loss entries,
  Power Integrity net/terminals/settings/background receiver/result, KiTherm
  environment/background receiver/result, Switching & EM FastHenry/RLC state,
  Revision Lab current/baseline/diff and report status, and datasheet
  extraction state plus optional AI command/output state),
- a cached `Arc<GpuScene>` and a dirty flag.

`Document::ensure_scene` rebuilds the CPU scene when 3D layer visibility, net
highlight, scene mode, project or the thermal result/mode/overlay changes.
Selection itself does not require a mesh rebuild; it is drawn as an overlay.
The scene revision is carried to the GPU callback so the vertex buffer is
uploaded only when the CPU scene changes.

Layer visibility uses:

- 2D: top-side preset shows top copper, Edge.Cuts and F.SilkS. Bottom view
  toggles to bottom copper/silk. Technical layers have active-in-view state.
- 3D: copper and silkscreen are active; masks, paste, fab and courtyard are not
  rendered in 3D. The sidebar states this.
- Exploded stack mode: visible copper layers are separated by a fixed 7 mm
  pitch. Entering the mode from the UI selects the Iso camera to avoid overlap.

This separation keeps 2D layer inspection and 3D copper inspection useful
without implying that every KiCad fabrication layer has a 3D representation.

## 4. Rendering

### 2D

- The canvas uses `egui::Painter` clipped to its rectangle.
- World→screen transform maps millimetres to points, with X mirrored for the
  bottom side. Zoom anchors under the cursor. Primary drag pans; click selects
  except in measure mode.
- The board is filled from a cached triangulation with real holes/islands.
- Copper pours are muted toward the substrate colour; tracks/pads remain vivid.
  This is a visual choice that keeps routes legible over large planes.
- Component labels are priority-sorted (selected, hovered, then larger
  footprints) and collision-avoided in screen space. The complete list is
  always available in the Parts tab.
- Hit-testing is CPU-side and prioritised: pads, vias, footprints, tracks.
- Picking/selection uses board coordinates, not screen pixels, so switching
  Top/Bottom preserves the logical item.
- Net highlight dims unrelated copper and uses the interface accent for the
  selected net. Zones remain semi-transparent when highlighted.
- When a thermal result exists and the thermal mode/overlay is active, active
  board cells are painted as a translucent temperature mesh above the board,
  with a temperature legend/hotspot marker and a cursor temperature read-out.
  The mesh is derived from solver cell temperatures, not a decorative gradient.
- Distance measurement is a geometric 2D tool and is not an electrical
  parameter.

### 3D

The 3D view is a real wgpu render.

1. `scene.rs` expands the shared 2D geometry into triangles with normals and
   linear PBR-lite materials.
2. `View3D` computes a perspective orbit camera. It uses glam's right-handed
   camera helpers with the DirectX/WebGPU projection convention (NDC Z 0..1,
   Y-up).
3. An `egui_wgpu::CallbackTrait` implementation prepares an offscreen target:
   - RGBA8 sRGB colour (MSAA x4 when supported, otherwise x1),
   - resolved single-sample colour texture,
   - Depth32Float depth attachment.
4. A background shader paints a subtle studio gradient; a lit scene pipeline
   draws the board with depth testing and two-sided normal handling.
5. A display pipeline draws the resolved texture as a fullscreen quad within
   egui's render pass and viewport. Egui remains responsible for the window and
   UI.
6. Selection boxes, component labels, warnings, help text and the axis gizmo
   are egui overlays projected with the same camera.

The scene contains:

- extruded board with side walls and real cutouts,
- top/bottom or exploded copper zones, tracks, pads and vias,
- optional per-cell thermal overlay quads, rendered above the board surface
  with unlit material colour,
- silkscreen lines/fills,
- package envelopes for footprints (from `F.Fab`/`B.Fab` bounds when present,
  otherwise the footprint bounds) with heights estimated from package type,
- non-plated holes.

The 3D camera uses smooth goal/current interpolation. Drag orbits, Shift-drag
or secondary/middle drag pans, scroll zooms, double-click/`Fit` refits.

### Why offscreen instead of drawing directly in egui's pass

Egui's main render pass does not provide a depth attachment for our 3D scene.
Drawing directly there would make depth ordering and MSAA impossible without
changing egui internals. The offscreen target keeps the renderer independent
and permits future result volumes/meshes to reuse the same path.

## 5. Background work, cancellation and errors

- File parsing runs on a `std::thread` and returns via an `mpsc` channel.
  Egui context repaint requests wake the UI.
- Board, schematic and BOM import run inside that project-load job; schematic/
  BOM parse problems become warnings/findings and never discard a valid board.
- When schematics exist the same job resolves a root schematic and invokes
  optional `kicad-cli` for netlist extraction. Missing KiCad or annotation
  warnings become findings; the board import still succeeds.
- A new import replaces the previous receiver; stale work cannot overwrite the
  current document.
- The sidebar/inspector/canvas all run on the UI thread and only read immutable
  board geometry. Scene rebuild is CPU work but currently runs in `update` when
  needed; for the tested 60-footprint board it is fast enough. Large-board
  off-thread scene building is a future optimisation.
- Status/loading/error states are explicit. Errors when a previous document is
  open become non-destructive toasts; a failed import with no document gets the
  full error page.
- Screenshot mode drives 40 frames after load before invoking egui's viewport
  screenshot callback, saves RGBA8 PNG with the `image` crate and closes the
  window. It is a QA hook, not an analysis feature.
- The LTspice waveform file picker/parse and the thermal/loss application are
  currently synchronous on the UI thread. The ideal-CCM operating-point
  calculation is also synchronous and cheap. Very large waveforms and long
  external solves still need a future job/cancel path.
- A KiTherm run is started on a `std::thread`; the Thermal panel polls an
  `mpsc` receiver, stores the result only if the current request still matches
  the request sent to the worker, and discards stale output otherwise. There
  is no cancellation of the external process yet.
- A DC current solve is also started on a `std::thread` with a cloned board and
  request/result channel. The PI panel polls it, discards results whose
  request no longer matches the current inputs, and repaints while running.
  Cancellation and multi-terminal UI operation are future work.
- FastHenry U-loop runs use the same background-thread/stale-request pattern;
  the RLC calculation is cheap and synchronous.
- Revision Lab baseline imports run on a background thread from the UI and
  synchronously on CLI startup (`--baseline`) so `--report` can include the
  completed diff. Report rendering/writing is synchronous.
- Datasheet extraction runs on a background thread from the UI and
  synchronously for `--datasheet` startup so a startup report can include the
  source/version/counts.
- AI review runs on a background thread with a 180 s timeout; the report
  context is generated on the UI thread when the user requests a review.

There is no async runtime or network client in the core path.

## 6. Validation and provenance

`audit_board` checks structural facts:

- missing/invalid thickness,
- no copper layers / single-layer warning,
- missing stackup,
- missing or open/fallback outline,
- duplicate or missing references,
- empty component values,
- degenerate tracks and implausible vias,
- custom-pad approximation notice,
- pads without nets,
- 3D model coverage,
- explicit "not electrical DRC" scope.

Import adds:

- skipped track/pad counts,
- unresolved net codes,
- unfilled copper zones,
- footprint-embedded zone skips,
- copper-graphic connectivity limitations,
- project/schematic/BOM availability and malformed project metadata.

Findings carry severity, a stable code/title, detail and an `ItemRef` for
selection. The inspector and board overview distinguish:

- **KICAD FILE** values,
- **GEOMETRY**-derived lengths/extents,
- **VISUAL ESTIMATE** package envelopes,
- computed analysis results kept in the Analyze workspace with their model
  labels and limits rather than being presented as file/geometry facts.

Computed thermal/SI/power-loss results stay separate from file and geometry
facts and keep their model assumptions/warnings. Component fields show their
source and source detail, conflicts between sources are flagged, loss entries
label their origin (manual, model estimate or LTspice waveform), and topology
hints carry evidence/confidence plus a confirmation requirement. Netlist
provenance retains the exporting tool and any annotation warnings. A general
persisted provenance record for solver/model identity/version and complete run
conditions is still future work.

## 7. Extension points (current)

- Add a layer colour in `theme::layer_color`.
- Add a supported board/graphics node in `cs-kicad::importer` and expose it in
  `cs-core`; add validation findings for unsupported cases.
- Add a scene primitive in `scene.rs` (the `MeshBuilder` has oriented triangles,
  quads, discs, annuli, ribbons and boxes).
- Add or extend an analysis model in `cs-analysis` with readiness, result,
  warning/assumption types and analytic tests, then expose only its engine
  outputs through `cs-app`/Analysis UI.
- Add an inspector case and `ItemRef` variant.
- Add palette/font/theme changes in `theme.rs`; UI primitives in widgets.
- Add a CLI display/selection option in `main.rs` + `LaunchOptions`.

Keep `cs-core` free of UI concerns. Keep solver-specific I/O in separate
adapters. Do not put solver file formats in `Document` or the inspectors.

## 8. Planned modules and interfaces

The 20 product modules are mapped to crates as follows. Four workspace crates
exist today: `cs-core`, `cs-kicad`, `cs-analysis` and `cs-app`.

| Product module | Planned crate/module | State |
|---|---|---|
| Application shell | `cs-app` | present |
| UI/workspace manager | `cs-app` | present, basic layouts |
| KiCad importer | `cs-kicad` | present (board geometry, schematic symbol inventory, BOM, optional `kicad-cli` netlist; no native netlister) |
| PCB geometry engine | `cs-core` + `cs-app::polygon` | present, incremental |
| Component intelligence | `cs-kicad` raw import + `cs-analysis` reconciliation + `cs-app` UI | partial (provenance/classification/topology hints; no persistent component DB; datasheet references can be read as local PDF text) |
| Datasheet retrieval | `cs-engines::datasheet` + `cs-app::datasheet_ui` + future provider adapters | partial (local PDF text extraction; no provider fetch/cache/OCR or automatic ratings) |
| Operating conditions | `cs-analysis` profiles + `cs-app` editor | partial (per-session profiles, ideal-CCM operating point and loss entries; no persistence) |
| Electrical analysis | `cs-analysis` | partial (ideal lossless transmission line, ideal-CCM currents and first-order component losses; no circuit simulator) |
| Thermal analysis | `cs-analysis` (board plane) + `cs-engines`/KiTherm (3D) | partial (steady-state 2D board plane plus optional KiTherm 3D source/package runs; no Elmer selection, airflow or transient) |
| Current/return path | `cs-analysis::current` | partial (selected-net DC sheet-current with stackup/via barrels, one source/sink in UI/CLI and a 2D overlay; no AC/skin/3D) |
| Parasitic extraction | `cs-engines`/FastHenry loop + `cs-analysis::switching` | partial (user-entered U-loop R/L and lumped RLC; no board-copper mapping, FasterCap, NEXT/FEXT or stripline/multi-aggressor coupling) |
| Coupled signal integrity | `cs-analysis::coupling` + `cs-app` SI panel | partial (one symmetric outer-layer microstrip aggressor/victim pair; nearest parallel spacing and modal Z0e/Z0o/k; no NEXT/FEXT, stripline or multi-aggressor) |
| Electromagnetic analysis | `cs-em` planned | Phase 6 |
| Simulation orchestration | `cs-analysis` direct calls + `cs-engines` external adapters | partial (direct thermal/SI/loss-to-thermal calls, background DC-current, FastHenry and KiTherm runs; no generic job/cancel interface) |
| 2D renderer | `cs-app::view2d` | present |
| 3D renderer | `cs-app::view3d` + `renderer3d` + `scene` | present |
| Result processing | `cs-analysis` types + `cs-app` views; `cs-results` future | partial (in-memory thermal/SI/power/current/RLC/revision results; no persistence/cache) |
| Revision comparison | `cs-analysis::revision` + `cs-app::revision_ui` | partial (session baseline structural summary diff; no segment geometry, baseline persistence or electrical result diff) |
| Report generation | `cs-app::report` (Markdown) | partial (session Markdown report; no HTML/PDF/CSV/JSON, templates or saved runs) |
| Local project DB | `cs-store` planned | Phase 2/3 |
| Optional AI assistance | `cs-engines::ai` + `cs-app::assistant_ui` | partial (off-by-default external command, report-grounded review, advisory-only; no bundled model/provider, actual model validation or datasheet-grounded prompts) |
| Plugin/extension manager | `cs-plugins`/host API planned | Phase 8 |

The current slice uses direct typed APIs (`ThermalSettings`/`ThermalResult`,
`SignalLine`/`StepResponse`, `ComponentInventory`, `OperatingProfile`,
`LossEntry`, `LtspiceWaveform`) rather than a generic engine trait. The
broader contract below remains the target for higher-fidelity/external
engines, persistence and reporting:

- `OperatingProfile` — reusable user input (voltages, load, frequency, ambient,
  cooling, duty/transient conditions) with units and provenance.
- `AnalysisRequest` — capability kind + selected nets/components + operating
  profile + solver settings.
- `AnalysisReadiness` — applicable / unavailable / needs-input, with explicit
  reasons (missing geometry, material, model, operating condition or solver).
- `SimulationEngine` trait — stable identity/version, `assess`, `prepare`,
  `run` with progress/cancellation channel, `collect`, normalized output.
- `RunContext` — temporary workspace, log sink, progress, cancellation flag,
  recorded environment and solver version.
- Normalized result maps: spatial fields keyed to board/copper geometry,
  per-item scalar results, hotspots, assumptions/limitations and provenance.
- Output cache keyed by project hash + inputs + solver version + configuration.

Adapters must not claim a result is valid beyond its model. See
[SIMULATION_ENGINES.md](SIMULATION_ENGINES.md).

## 9. Current architectural risks / refactors to consider

1. **`Document` mixes project data and UI state.** For solver jobs and saved
   project files, split into `ProjectData` (serialisable) and `WorkspaceState`
   (views, selection) with a migration path. Do this before project-file
   persistence rather than after.
2. **`Board` is immutable after import** except derived summaries. Future live
   edits/revisions need an explicit revision model and scene/result invalidation.
3. **3D scene rebuild is synchronous.** Move large-board mesh generation to a
   worker with versioned results.
4. **Custom pads/STEP models require a real geometry kernel or a carefully
   scoped tessellator.** Never use the envelope for solver geometry.
5. **Solver licensing is unresolved.** GPL/AGPL tools should be optional
   external adapters unless the product license and distribution model are
   changed deliberately. The future plugin API must not accidentally link
   incompatible code.
6. **Project-file format compatibility needs regression fixtures** from real
   KiCad 6–10 installations, not only the two synthetic fixtures.
7. **No CI yet.** Add formatting, tests, and Linux packaging checks before
   expanding the feature surface.
8. **First-order analysis models can be over-read.** The board-plane thermal,
   lossless microstrip/stripline and ideal-CCM operating-point results are intentionally
   narrow; keep their labels, assumptions and limits attached to every view
   and validate before extending them.
9. **Connectivity/topology recognition has a real external dependency and
   limited coverage.** Netlist extraction requires `kicad-cli`; recognized
   stages currently cover four-switch buck-boost and synchronous buck/boost.
   Component-mix fallback hints and unresolved half-bridge cases must not drive
   automatic currents/losses without confirmation. Datasheet content and a
   persistent component library/cache are still missing.
10. **KiTherm is a GPL external process with a temporary workspace.** It
    requires an installed KiTherm plus Gmsh and a solver; SPARTA is AGPL.
    Do not bundle those binaries without a licensing decision. Runs currently
    lack cancellation/stale-process control, and the temporary mesh and
    KiTherm project are discarded. Keep its source/body temperatures distinct
    from a datasheet-grounded junction-temperature model.
11. **DC current distribution is a sheet-current approximation, not a field
    sign-off solver.** Drill holes are not removed in-plane, current enters at
    pad-center cells, component pins/solder and netless copper graphics are
    excluded, and skin/proximity/inductive/transient effects are absent. It is
    useful for comparing copper paths, drops and sharing, but must be labelled a
    first-order DC model. Only a 2D selected-layer density overlay exists.
12. **The FastHenry integration is a user-entered loop tool, not board
    extraction.** Actual traces/zones/vias and component bodies are not mapped.
    FastHenry's upstream license file is missing (Nixpkgs treats it as
    LGPL-2.0-only), so it remains external. FasterCap/openEMS are absent, no
    capacitance or full-wave solver is available, and the RLC model is lumped
    with user-supplied capacitance. The separate coupled-microstrip modal
    estimate is not a FastHenry/EM result.
13. **Revision/report is a session-level structural workflow.** The FNV-1a
    fingerprint is not cryptographic and the diff is not a segment-by-segment
    geometry or electrical comparison. Baselines are not persisted across app
    restarts, reports are Markdown only, and missing analyses are explicitly
    listed as not run rather than inferred.
14. **Datasheet text is local reference extraction, not an authoritative data
    source.** It can be incomplete or layout-distorted, may require OCR for
    scanned PDFs (not implemented) and is never consumed by a solver. Provider
    lookup, persistent caching and automatic parameter/rating extraction are
    absent.
15. **Optional AI text is advisory and non-deterministic.** The user supplies
    and runs the command with their own permissions/environment; CircuitScope
    bundles no model or credentials and makes no network request itself. AI
    output is excluded from reports and never feeds a solver. Prompt-injection
    resistance, provider quality and model correctness are not guaranteed or
    validated.
16. **Coupled microstrip is a one-pair modal estimate.** It covers one
    symmetric aggressor/victim pair on an outer microstrip layer, uses the
    nearest nearly-parallel edge spacing (5° and ≥0.25 mm overlap), an
    equal-width average and zero-thickness strips. NEXT/FEXT voltages,
    stripline/multi-aggressor coupling, dispersion, vias and field-solver
    validation are absent; the coupling coefficient must not be read as a
    crosstalk voltage.
17. **Line loss is a formula estimate.** User-supplied conductivity and loss
    tangent drive a surface-resistance conductor perimeter approximation and
    standard dielectric attenuation. Roughness, finite-thickness/edge-current
    corrections, dispersion, radiation, lossy transients and field-solver
    validation are absent; stackup copper/loss-tangent values are not
    automatically taken from the board.
18. **2D/3D track joins, substrate defaults and 3D Z offsets are visual only.**
    Round vertex joins/caps, the neutral fallback mask color, pour tint and
    synthetic separation between board, pours, tracks, pads and vias make the
    views readable and avoid depth fighting. They are not part of the imported
    geometry or any electrical/thermal calculation; analysis uses the `Board`
    tracks, lengths, stackup and zone data.

## 10. Related documents

- [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md)
- [TECH_STACK.md](TECH_STACK.md)
- [SIMULATION_ENGINES.md](SIMULATION_ENGINES.md)
- [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md)
- [docs/VALIDATION.md](docs/VALIDATION.md)
