# Phase 0 Technical and Feasibility Report

**Date:** 2026-12-24  
**Author:** Navelect CircuitScope development  
**Scope:** Foundation research for a native KiCad-first PCB engineering
workspace. This report covers import, UI/rendering technology, solver
candidates, licensing and the recommended delivery sequence. It is not a
validation report for any thermal/EM solver.

> **Implementation update (2026-12-25, later work):** this report remains the
> Phase 0 baseline. Analysis slices have since been implemented in
> `cs-kicad`/`cs-analysis`/`cs-app`: steady-state 2D board-plane thermal,
> first-order microstrip/lossless-line signal integrity, schematic/BOM
> component intelligence, operating profiles, first-order component losses,
> LTspice CSV import and a loss-to-thermal workflow. The statements below
> about no solver being integrated describe the Phase 0 snapshot; see
> [DEVELOPMENT_STATUS.md](../../DEVELOPMENT_STATUS.md),
> [SIMULATION_ENGINES.md](../../SIMULATION_ENGINES.md) and
> [VALIDATION.md](../VALIDATION.md) for the current analysis status and limits.

---

## 1. Executive summary

The project is feasible as a native Rust desktop application with:

1. a direct, offline KiCad board importer;
2. an egui/eframe workbench with a custom wgpu 3D viewport;
3. a UI-independent physical board model; and
4. optional external-process adapters for thermal, current/path, parasitic and
   electromagnetic solvers.

The 0.1.0 foundation prototype confirmed the first three points:

- real KiCad boards import with accurate footprint placement (checked by
  pad-to-copper connectivity on three boards),
- 2D and 3D render the imported geometry, including four-layer stackups,
  zones, pads, tracks, vias, silkscreen and selection/highlight states,
- the wgpu offscreen renderer works with depth and MSAA.

The main remaining risks are **not** basic UI feasibility. They are:

- implementing STEP/VRML component geometry without misrepresenting it;
- obtaining trustworthy operating conditions/loss inputs;
- solver prep/meshing for real PCB geometry;
- validation and numerical-limit claims; and
- licensing/distribution of GPL/AGPL tools and restrictive mesh libraries.

The recommended first solver is thermal, using KiTherm as an optional external
GPL process after a headless/automation and licensing review. Do not expose
thermal/current/EM results until each engine has analytical and reference
validation.

## 2. Constraints and success criteria

Product requirements driving the technical choices:

- serious engineering-grade desktop application with modular architecture;
- automatic KiCad project/pcb/schematic import as the primary path;
- accurate 2D and 3D visualisation of the **actual** board;
- local, offline-first operation with no AI/API-key dependency;
- clean separation of calculation/solver logic and UI;
- human-readable findings and provenance;
- no invented solver results; explain unavailable analyses;
- extensible to thermal, current-density/return-path, parasitic and EM
  analyses;
- reasonable cross-platform path (Linux first, Windows/macOS later).

## 3. KiCad import approach

### 3.1 Options considered

| Option | Feasibility | Main limitation |
|---|---|---|
| KiCad Python SWIG `pcbnew` | Works with a matching KiCad Python environment | Couples the app to KiCad's bundled Python/ABI; poor standalone UX |
| KiCad IPC API | Stable and language-agnostic | At review time, required a running KiCad GUI; headless support is a future KiCad release feature |
| `kicad-cli` | Good for exports/DRC/BOM automation | Not a general board-geometry API; not guaranteed installed |
| Direct S-expression parser | Works offline and headless; full control of errors | We own compatibility as format evolves |

The direct parser was selected. KiCad's board format is a documented
S-expression grammar. KiCad 9/10 IPC being GUI-bound would make a live KiCad
installation a prerequisite for the primary workflow; direct parsing avoids
that and fits an offline-first product.

Sources:

- KiCad PCB file format: <https://dev-docs.kicad.org/en/file-formats/sexpr-pcb/>
- KiCad IPC API docs: <https://dev-docs.kicad.org/en/apis-and-binding/ipc-api/for-addon-developers/>

### 3.2 What the importer must preserve

- Board/copper layer order and stackup/material/thickness values.
- Outline/cutout loops as actual polygons, including islands and holes.
- Footprint placement/rotation/side and board-level net resolution.
- Pads: shape, layers, drill, round-rect ratio, net, position.
- Tracks: layers, endpoints/mid-arc, widths, net, arc sampling.
- Vias: position, pad/drill size, layer span, net.
- Zones: outlines and filled copper polygons; do not invent copper when the
  file has no fill.
- Silkscreen and other graphical layers, plus 3D model references.
- Source values without silent replacement; display fallbacks are labelled.

### 3.3 Result of the import spike

The implementation parsed the deterministic KiCad 10 name-net fixture and the
KiCad 7 numeric-net fixture, then imported real boards:

| Board | Footprints | Pads | Tracks | Vias | Nets | Layers |
|---|---:|---:|---:|---:|---:|---:|
| SGP40-D-R4 | 15 | 35 | 80 | 5 | 5 | 2 |
| sneaky_assistant | 60 | 256 | 425 | 57 | 67 | 4 |
| Chill_vandu | 59 | 206 | 433 | 61 | 67 | 2 |

Pad-centre proximity to a same-net track endpoint/via was 74.3 %, 66.8 % and
90.3 % of testable pads respectively. This measures geometry alignment and
catches mirror/rotation mistakes; it is not an electrical yield metric. Details
are in [../VALIDATION.md](../VALIDATION.md).

The four-switch buck-boost project supplied as the preferred reference has a
79-byte, empty `.kicad_pcb` placeholder at review time. Its schematic and
libraries exist, but no board geometry is available. This is a project input
issue, not an importer failure; we did not manufacture a board from the
schematic.

### 3.4 Format risks

- KiCad's file format evolves. We need fixtures from multiple major versions.
- Custom pads currently render as an enclosing rectangle; this is not exact
  geometry and must not feed solvers.
- Footprint-embedded copper zones and exotic constructs are reported/skipped.
- 3D model references are recognized but STEP/VRML is not tessellated yet.
- Copper graphical shapes are not net-associated in the current model.

Emerging Rust crates (`kicad-tools-rust`/`ecad-model`/`pcb-scene3d`,
`kiutils-rs`) were reviewed as possibilities but were considered too young to
be the foundation. That decision can be revisited component-by-component.

## 4. UI, 2D and 3D technology

### 4.1 Framework comparison

| Framework | License | Fit for dense native workbench | Custom 3D | Main drawback |
|---|---|---|---|---|
| egui/eframe | MIT OR Apache-2.0 | Very good | Direct wgpu access | API churn; custom panels/workflow |
| iced | MIT | Good | Possible, more bespoke | Less direct CAD overlay patterns |
| Slint | GPLv3/commercial | Good | Less direct | License model; custom 3D integration |
| Bevy | MIT OR Apache-2.0 | Heavy | Built-in wgpu | Game ECS loop/UI overhead |
| Tauri | MIT OR Apache-2.0 | Good for forms | three.js via webview | Webview runtime/GPU variability, JS boundary |
| VTK/ParaView | BSD-3-Clause | Strong visualisation | Built-in | Large C++ embedding; bespoke PCB UI still needed |

**Chosen:** egui/eframe for the workbench + custom wgpu for 3D. It keeps the
product native, permits a custom 2D overlay painter, and gives direct GPU
control for future result meshes.

### 4.2 2D feasibility

- Board polygons with holes are triangulated with `earcutr` (ISC).
- Copper/pad/track/via geometry comes from the same model as 3D.
- CPU hit-testing and layer visibility are fast for the tested 60-footprint
  board.
- Graphic arcs/circles are sampled at import; the 2D view uses no KiCad runtime.
- Net highlighting and measurement operate on the imported geometry.

### 4.3 3D feasibility

- Egui's main pass has no depth buffer. Drawing 3D directly there was rejected.
- The custom path renders coalesced board geometry into an offscreen RGBA8
  colour target with Depth32Float and MSAA x4 (fallback x1), then composites it
  into egui's pass.
- Orbit input, fitting, picking and overlays are all possible; selection and
  net highlighting work in both views.

Limitations found:

- Package envelopes are not real STEP/VRML geometry. Mechanical accuracy is
  limited by the source footprint/datasheet.
- A custom translucent result overlay requires care with depth and transparency.
  Future field volumes will need a dedicated render pass/pipeline.
- Performance on real GPUs is not yet benchmarked; the verification
  environment used software Vulkan.

### 4.4 Coordinate and transform findings

The coordinate rules that caused the most risk:

- KiCad board coordinates are Y-down.
- Footprint local coordinates rotate via
  `x'=x cos(a)+y sin(a)`, `y'=-x sin(a)+y cos(a)`.
- Back-side child coordinates in KiCad 10 already use the stored frame; applying
  an extra mirror misplaces pads relative to tracks. The model therefore does
  not apply a second mirror; this was validated by connectivity on real boards.
- 3D converts board Y to its world -Y and centres Z on the board mid-plane.

## 5. Solver landscape

The detailed assessment is in [../../SIMULATION_ENGINES.md](../../SIMULATION_ENGINES.md).
Summary below is as of 2026-12-24.

### 5.1 Thermal

**KiTherm** (<https://github.com/samerps/KiTherm>, v0.4.0 at review):

- 3D board thermal with stackup/copper/vias/parts, radiation/convection,
  heatsinks/cold plates/TIM, mesh (Gmsh+SPARTA/Elmer) or Apple-Silicon GPU
  voxel route.
- External browser UI plus CLI helpers/project files; a headless orchestration
  spike is still required.
- GPL-3.0-or-later; dependencies include GPL Gmsh and AGPL SPARTA.
- Upstream reports validation against measured boards. Those claims must be
  reproduced by us for our supported cases.
- **Recommended thermal candidate** as an optional external process.

**KiThermal** (<https://github.com/Fanefo/kicad-thermal>):

- MIT 2.5D finite-difference plugin; fast and simple.
- No strong independent validation evidence found in the review.
- Useful as an algorithmic reference or preview only after validation.

Elmer FEM (GPL/LGPL components) is a general multiphysics fallback and can be
used through KiTherm. Gmsh is GPL. SPARTA is AGPL.

### 5.2 Current distribution / return path

**KiPI** (<https://github.com/hemalchevli/KiPI>):

- Current-density/voltage-drop/DC PI plugin with useful workflow ideas.
- GPL-3.0-or-later; author describes v0.5.0 as alpha, “vibe coded”, with no
  accuracy assurances.
- Requires the Triangle Python package;
  the project's own README notes Triangle is not open source and needs a
  commercial license for commercial use.
- Not suitable for direct embedding. Treat as a reference; build a validated
  current/path engine or choose another external solver.

### 5.3 Parasitics

**FastHenry2** (<https://github.com/ediloren/FastHenry2>):

- Quasi-static 3D inductance/resistance extraction.
- No top-level license file in the reviewed repository; Nixpkgs packages it as
  LGPL-2.0-only. Confirm terms before distribution.

**FasterCap** (<https://github.com/ediloren/FasterCap>):

- Capacitance extraction; LGPL-2.1-or-later per upstream README.

Both require a meaningful conductor-solid and port preparation step from our
board geometry. This is non-trivial and needs its own milestone.

### 5.4 Electromagnetic

**openEMS** (<https://github.com/thliebig/openEMS-Project>):

- Mature 3D FDTD, GPL-3.0-or-later; Linux/Windows; Python/Octave interfaces.
- Strong candidate for optional external full-field analysis, but geometry,
  ports/excitation and field post-processing are significant.

**Palace** (<https://github.com/awslabs/palace>):

- Apache-2.0 high-performance FEM; MPI and heavy install footprint.
- Better as a future optional HPC engine than an initial desktop integral.

**kicad-em-fdtd** (<https://github.com/zrecore/kicad-em-fdtd>):

- MIT; Vulkan FDTD prototype with animated fields and S11.
- At review time: macOS Apple-Silicon working prototype, Linux/Windows later,
  KiCad plugin untested, no measurement validation. Watch item only.

### 5.5 Why no solver is integrated in 0.1.0

None of these tools can be presented as validated, installed and automated
end-to-end in this milestone. Integrating a solver requires normalization,
meshing/geometry preparation, operating inputs, versioning, licensing and
validation—not just a subprocess call. The product's credibility depends on not
showing attractive but unsupported field images.

## 6. Licensing assessment

| Component | License/terms | Proposed handling |
|---|---|---|
| eframe/egui/wgpu/glam/image/serde | MIT and/or Apache-2.0 | OK for app; keep notices |
| earcutr | ISC | OK |
| rfd | MIT | OK |
| Inter, JetBrains Mono | SIL OFL 1.1 | Bundled with license texts |
| KiTherm | GPL-3.0-or-later | External optional process; legal review before redistribution |
| Gmsh | GPL | External/shared tool; review |
| SPARTA (KiTherm dependency) | AGPL-3.0-or-later | External; AGPL review |
| Elmer | GPL/LGPL components | External initially |
| KiPI | GPL-3.0-or-later + Triangle commercial restriction | Reference only; do not bundle |
| FastHenry2 | LGPL-2.0-only per Nixpkgs; no top-level upstream license file | Verify and keep external |
| FasterCap | LGPL-2.1-or-later | External optional |
| openEMS | GPL-3.0-or-later | External optional |
| Palace | Apache-2.0 | Possibly future integration/optional |
| kicad-em-fdtd | MIT | Watch; not ready |
| VTK/ParaView | BSD-3-Clause | Optional export/visualisation; not embedded now |

The application’s own license is still undecided. This must be resolved before
public distribution. Nothing here is legal advice.

## 7. Recommended architecture and sequence

```text
cs-core (domain)
   ▲
cs-kicad (import)                  cs-analysis (future orchestration)
   │                                  ├── cs-thermal
   ▼                                  ├── cs-current
cs-app (egui + 2D)                    ├── cs-parasitics
   ├── scene → wgpu 3D                └── cs-em
   ├── inspectors
   └── reports (future)
```

Recommended phases (full detail in [../../ROADMAP.md](../../ROADMAP.md)):

1. **0.1 foundation**: import, 2D/3D, validation, provenance (delivered).
2. **Phase 2**: schematic/BOM, part intelligence/provenance, local database.
3. **Phase 3**: operating conditions/loss models + thermal adapter and
   validation.
4. **Phase 4**: current/return-path solver.
5. **Phase 5**: parasitic extraction with conductor-solid/mesh preparation.
6. **Phase 6**: EM/switching analysis with strict physics boundaries.
7. **Phase 7**: reports/reproducibility/revision comparison.
8. **Phase 8**: optional AI explanation, plugins and distribution polish.

### 7.1 Proposed solver-adapter contract

- Normalized operating profile (voltage/current/frequency/ambient/cooling etc.)
  with units and provenance.
- Readiness assessment listing exact missing inputs: geometry, material,
  model, operating condition or solver executable.
- Preparation/output conversion kept per engine.
- Structured run record: engine + version, configuration, mesh/geometry
  hash, logs, progress, cancellations, warnings/limitations.
- Results mapped to board geometry/nets/components and clearly labelled with
  solver/physics.
- Cache keyed by project+geometry hash, profile, engine version/config.

### 7.2 Validation gates

- Thermal: 1D/2D analytical cases, published cases, comparisons where available.
- Current: resistor-network/analytical case; current conservation; plane split.
- Parasitics: analytic parallel plate, loop inductance, stripline/microstrip.
- EM: free-space/near-field sanity, mesh/solver convergence, measurements where
  available.

Do not ship any solver feature on exit-code-zero alone.

## 8. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| KiCad format evolution | Import breaks | Multi-version fixtures, parser diagnostics, optional real-board tests |
| Footprint mirror/rotation error | Wrong geometry → wrong analysis | Verified convention + connectivity regression tests |
| Approximate pads/3D bodies | Wrong mechanical/thermal data | Flag approximations; do not use for solvers; build real geometry importer for analysis |
| Solver licensing | Redistribution restriction | External adapters; no bundling without review; legal decision |
| GPL mesher/SPARTA dependency | Obligations | Keep external; do not link into app by default |
| Missing operating/loss inputs | Wrong or fake results | Readiness/input workflow; provenance per value; never infer dimensions silently |
| Huge STEP/CAD dependency | Schedule/complexity | Scope STEP support; consider external tessellation/export path |
| GPU compatibility | Rendering failure | wgpu; test Vulkan/GL backends on target OSes; software fallback |
| Cross-platform drift | Linux-only product | CI, real-machine tests, Windows/macOS packaging phase |
| Result trust | Product credibility | Analytical validation, limits, assumptions, no overclaiming in UI/reports |

## 9. Feasibility conclusions

- **Import:** feasible; implemented and exercised on real 2/4-layer boards. The
  main limitation is structural/format coverage, not viability.
- **2D/3D:** feasible; custom wgpu offscreen rendering works with depth/MSAA,
  selection and highlights. Real-GPU performance measurement remains.
- **UI:** feasible; egui supports a dense branded workbench and direct custom
  drawing. API churn is a maintenance cost.
- **Component models:** unresolved within this milestone. Envelopes are a
  deliberate placeholder and must be replaced before mechanical/thermal
  reliance.
- **Solvers:** technically feasible via external adapters, but licensing,
  geometry preparation, validation and trustworthy inputs are the hard parts.
  A thermal spike using KiTherm is the most credible next step.
- **Overall:** proceed with the native Rust/egui/wgpu architecture and
  incremental, validation-gated solver phases. The foundation is viable.

## 10. Research limitations

- Upstream repositories and versions change; re-check before implementing.
- Upstream accuracy claims were not independently reproduced for this report.
- The verification environment had no hardware Vulkan device, so performance
  and driver-specific behaviour were not benchmarked.
- Only two synthetic format fixtures plus three external boards were exercised;
  a larger corpus across KiCad 6–10 is required.
- License summaries are based on reviewed repository/package metadata and may
  require legal confirmation for redistribution.

## 11. Sources

- KiCad board file format: <https://dev-docs.kicad.org/en/file-formats/sexpr-pcb/>
- KiCad IPC API: <https://dev-docs.kicad.org/en/apis-and-binding/ipc-api/for-addon-developers/>
- KiTherm: <https://github.com/samerps/KiTherm>
- KiThermal: <https://github.com/Fanefo/kicad-thermal>
- KiPI: <https://github.com/hemalchevli/KiPI>
- FastHenry2: <https://github.com/ediloren/FastHenry2>
- FasterCap: <https://github.com/ediloren/FasterCap>
- openEMS: <https://github.com/thliebig/openEMS-Project>
- Palace: <https://github.com/awslabs/palace>
- kicad-em-fdtd: <https://github.com/zrecore/kicad-em-fdtd>
- Elmer licensing: <https://www.elmerfem.org/blog/license/>
- VTK: <https://vtk.org/> · ParaView: <https://www.paraview.org/>
