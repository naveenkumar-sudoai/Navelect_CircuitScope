# Simulation Engines — Research and Integration Plan

> Research snapshot: **2026-12-24**, updated **2026-12-25** for the implemented
> power-understanding/loss slice and optional KiTherm 3D thermal adapter.
> `cs-analysis` contains a first-party steady-state board-plane thermal solver,
> a per-layer DC sheet-current solver, a first-order microstrip/stripline
> lossless-line signal-integrity model, a lumped RLC switching-ringing model,
> component reconciliation/provenance and first-order component loss models with
> LTspice CSV import. `cs-engines` invokes an installed KiTherm/Gmsh/solver
> stack headlessly for 3D thermal trials and an installed FastHenry CLI for a
> user-entered U-loop deck, plus optional `pdftotext` for local datasheet
> reference text. This file remains the technical and licensing assessment for further
> external engines, not legal advice. Re-check current upstream versions,
> licenses and validation before shipping.

## 1. Principles

1. Use first-party models only where the physics is narrow, testable and
   honest about its limits; prefer proven external solvers for full
   Maxwell/3D-thermal/CFD problems.
2. Keep each solver behind an independent, optional adapter.
3. Record solver name/version, mesh/geometry preparation, materials, boundary
   conditions, operating conditions, assumptions, logs and numerical limits.
4. Validate analytical cases before complex boards and compare to measurements
   where possible.
5. Never turn a DC current-density solve or quasi-static extraction into an
   “EMI compliance” claim.
6. Keep GPL/AGPL tools external unless the product license/distribution model
   deliberately changes. Do not bundle restrictive meshing libraries without
   review.
7. The application must remain fully usable with no solver installed; it must
   explain why an analysis is unavailable.

External-tool discovery uses `PATH` plus `$XDG_BIN_HOME`, `$HOME/.local/bin`,
`$HOME/bin` and common system locations, preserving explicit
`CIRCUITSCOPE_*` overrides. This matters for app-menu launches whose PATH may
not include `~/.local/bin`.

## 2. Candidate summary

| Tool | Capability | License | Platforms / stack | Integration readiness | Decision |
|---|---|---|---|---|---|
| **KiTherm** | 3D thermal conduction/convection/radiation on KiCad boards; Gmsh+Elmer/SPARTA mesh route; GPU voxel route on Apple Silicon | GPL-3.0-or-later; Gmsh GPL; SPARTA AGPL; optional Elmer GPL/LGPL components | Python 3.10+, Linux/macOS/Windows per docs, external browser UI + CLI helpers | Headless CLI validated on SGP40 with Gmsh/SPARTA; external-process adapter integrated | **Integrated optional 3D thermal adapter (default solver path; Elmer not selected)** |
| **KiThermal** (Fanefo) | Lightweight 2.5D finite-difference PCB thermal plugin; anisotropic layers, thermal vias, heatsink/TIM | MIT | Python KiCad plugin; desktop | Simple and reusable ideas; independent validation evidence not established in the reviewed repo | Evaluate algorithms/reference; do **not** present as validated thermal engine |
| **KiPI** | DC power integrity, current density, via current, voltage drop, 3D view | GPL-3.0-or-later; **Triangle mesher dependency is not open source/commercial-use free** | Python KiCad 9/10 plugin; Windows-heavy; PySide6/VTK | Alpha, explicitly no accuracy assurances from author; mesh dependency/licence issue | Do **not** copy/bundle. Useful reference for workflow and current-density findings |
| **FastHenry2** | 3D quasi-static inductance/resistance extraction | Upstream repo has no top-level licence file; Nixpkgs packages it as LGPL-2.0-only | C, Linux/Windows; CLI/input-deck | Runs headless; adapter builds a user-entered U-loop deck; board-copper/zone/port mapping missing | **Partial adapter integrated (external unbundled tool; license verification still required)** |
| **Poppler `pdftotext`** | Selectable text extraction from local PDFs | GPL-2.0-or-later (Poppler) | CLI, Linux/Unix; installed in this environment | Version-probed; local PDF extraction validated; no OCR/provider/cache/auto-rating | **Reference-only local datasheet adapter integrated (external unbundled tool)** |
| **FasterCap** | 2D/3D capacitance extraction | LGPL-2.1-or-later per repo README | C++, Linux/Windows CLI | Not installed in the target environment; same geometry preparation problem | Phase 5 candidate, not integrated |
| **openEMS** | Full 3D FDTD EM field solver; graded meshes; time/frequency field dumps | GPL-3.0-or-later | C++, Linux/Windows, Python/Octave APIs | Not installed in the target environment; heavy setup/mesh and external-process packaging | Phase 6 candidate, not integrated |
| **Palace** | Full-wave 3D FEM, eigenmode/frequency/time domain, capacitance/inductance extraction | Apache-2.0 | C++/MPI/HPC, Spack/containers | Powerful but heavy for a desktop default; GPU/MPI install burden | Later optional HPC engine |
| **kicad-em-fdtd** | Vulkan FDTD PCB plugin with animated fields and S11 | MIT | C++, currently a macOS Apple-silicon prototype; Linux/Windows later; KiCad plugin untested | Early prototype; no measurement validation at review date | **Watch item**, not first-release dependency |
| **Gmsh** | 3D finite-element mesh generation | GPL | Cross-platform CLI/library | Already used inside KiTherm; can be a geometry mesher candidate | Use via external solver stack; review GPL |
| **Elmer FEM** | General FEM multiphysics | GPL/LGPL components | Cross-platform | Heavy direct integration; KiTherm can wrap it | Prefer through KiTherm initially |
| **VTK / ParaView** | Scientific visualisation/export | BSD-3-Clause | C++/Python | Large dependency; useful for exports and advanced inspection | Do not embed initially; optional VTU/ParaView export |

This table intentionally distinguishes “can solve” from “ready to integrate
without licensing or validation work”.

## 3. Thermal

The current 0.1.0 slice is an in-house steady-state board-plane solver, not a
replacement for the candidates below. It solves 2D finite-volume conduction
with top/bottom convection, stackup/cell copper coverage and component heat
sources, and exposes explicit readiness/warning types. It does not model
packages, junctions/cases, radiation, airflow, transient heating, vertical via
conduction or 3D spreading. Its analytical and real-fixture tests are listed in
[docs/VALIDATION.md](docs/VALIDATION.md). KiTherm is now integrated as an
optional headless external adapter for steady-state 3D board/package thermal
runs using Gmsh and its SPARTA/SciPy solver. Radiation/airflow/transient cases,
Elmer solver selection, cancellation and retained workspaces remain future
work.

### 3.1 KiTherm

Reviewed: <https://github.com/samerps/KiTherm> (README, docs tree, CLI helpers,
license references; upstream status at 2026-12-24, release v0.4.0).

Observed capabilities:

- Imports a `.kicad_pcb`, including stackup, copper, vias, parts and solder
  mask; can read STEP part models and a die inside.
- Heat sources per part, cold plate/heatsink/TIM, convection/radiation,
  ambient/airflow and controlled boundary conditions.
- Solver routes: Gmsh mesh + SPARTA or Elmer, or a GPU voxel grid (currently
  Apple Silicon/Metal; CUDA planned). The mesh route is the portable path.
- Results include maps, cross-sections, 3D view, coupling matrix, thermal
  network, sweeps, PDF report and Blender/ParaView export.
- Upstream reports checks against published measurements and textbook
  solutions, including 22 measured still-air boards. These are upstream claims
  that our validation phase must reproduce on our cases.
- External browser-based UI; CLI helpers exist for scripted/agent runs, and
  project/result JSON files exist. A headless orchestration spike is required
  before wiring it into CircuitScope.

Licensing:

- KiTherm is **GPL-3.0-or-later**.
- Gmsh is GPL; SPARTA is **AGPL-3.0-or-later** and is bundled by KiTherm.
- Elmer is mixed GPL/LGPL; optional.
- Keep it external, detect an installed executable/version, and do not bundle
  binaries by default. A commercial/closed-source CircuitScope distribution
  needs legal review even for process-level integration.

Phase 3 adapter plan:

1. Detect and version-check an installed KiTherm environment.
2. Build a project in the supported JSON format (power per component, ambient,
   airflow/convection, boundary conditions and stackup/material overrides).
3. Run the compute step headlessly with progress/cancel/log capture.
4. Parse temperatures per part/geometry from results.
5. Map component vs board-surface vs die/junction values separately; do not
   equate a package surface temperature with junction temperature.
6. Store the mesh/solver configuration, versions and assumptions with the run.
7. Validate against analytical plates/fins and a subset of upstream reference
   cases. Only then enable in the UI.

Fallback if licence/distribution constraints forbid KiTherm: use it only as a
reference during development, and integrate an equivalent external solver
through the same normalized interface.

### 3.2 KiThermal

Reviewed: <https://github.com/Fanefo/kicad-thermal>.

- MIT-licensed 2.5D finite-difference solver in a KiCad plugin with multi-layer
  lateral conduction, vertical via conductance, heatsink/TIM and forced
  convection.
- Fast (sub-100 ms claimed) and visually complete, but the reviewed material
  did not provide independent validation against measurements comparable to
  KiTherm.
- Possible uses: fast previews after independent validation, or a fallback for
  simple boards where its assumptions are appropriate. Do not label its output
  as validated CFD.
- Licence is permissive, but code maturity/accuracy would require review before
  integration.

### 3.3 Loss inputs

Thermal cannot be meaningful without electrical loss inputs. The current slice
implements a first-order subset with explicit data requirements:

- Implemented: MOSFET conduction (`Irms²·Rds(on)`) plus optional switching
  energy and gate-drive terms; diode forward and optional reverse recovery;
  inductor DCR; capacitor ESR; resistor I²R; manual loss; per-operating-profile
  entries, ideal-CCM operating-point currents and LTspice V×I waveform
  averaging. Each entry records whether it is manual, model-estimated or
  waveform-derived.
- Still required: temperature-aware `RDS(on)`, inductor AC/core loss,
  capacitor bias/frequency/temperature effects, connector/PCB copper loss,
  MOSFET body-diode/reverse recovery, and temperature-dependent parameter
  sweeps.
- Each input must record datasheet, circuit simulation, user measurement or
  user assumption. Missing optional terms are surfaced as partial results; no
  rating current is invented.

## 4. Current distribution and return paths

The current snapshot includes a first-party DC sheet-current engine
(`cs-analysis::current`) rather than a KiPI dependency. It rasterizes one
selected net's tracks, pads, filled zones and vias into per-layer resistive
sheets, adds plated via/pad barrel resistance from the stackup, applies
explicit terminal currents and solves a sparse Laplacian for voltage/current
density/copper loss. It is a controlled 2.5D DC model, not a full 3D field
solver and not a return-current coupling solver.

No existing candidate for AC/field-level current distribution is both mature
and straightforward to redistribute:

- **KiPI** is closest in workflow but is an alpha, GPL-3.0-or-later, uses the
  Triangle mesher, and the author explicitly gives no accuracy assurances. Its
  `requirements.txt` includes `triangle`, whose own terms are not an
  open-source licence suitable for blind commercial distribution. Treat it as
  a reference design, not a bundled dependency.
- The implemented DC engine is validated against analytical straight-trace and
  through-via cases and exercises `/VCC` and multilayer `GND` on SGP40. AC/skin/
  proximity effects, transient current, drill-hole removal, component pins and
  3D density rendering remain future work.
- Operating current is an input, not a property of a net name. A selected net
  must show “operating current unknown” until the user supplies an operating
  condition/circuit result.
- Return current through reference planes is a field solve, not “follow the
  guessed closest trace”. Any animation must be derived from the solved
  current-density/field.

AC/field-level current distribution may need an adapter interface plus an
optional external FEM/FVM tool rather than tying the product to KiPI.

## 5. Parasitic extraction

### FastHenry2

- Repository: <https://github.com/ediloren/FastHenry2>
- 3D quasi-static inductance/resistance extraction using multipole acceleration.
- The source repository has no top-level licence file at review time; Nixpkgs
  packaging metadata labels it LGPL-2.0-only. Verify upstream notices and
  binary redistribution terms before use.
- Requires an input deck of conductor filaments; our geometry layer must
  produce clean conductor solids and port definitions first.
- Current integration: `cs-engines::fasthenry` writes a U-shaped loop deck
  from user-entered length/width/cross-section/frequency, runs FastHenry in a
  temporary directory, parses `Zc.mat` R/X/L and records mesh/version
  provenance. The default 10×5 mm loop at 1 MHz returned 0.061577 Ω and
  20.753 nH; the resistance matches the analytic 25 mm conductor. Actual board
  tracks/zones/vias, component bodies and board ports are not mapped yet.

### FasterCap

- Repository: <https://github.com/ediloren/FasterCap>
- Capacitance extraction; repo README states LGPL-2.1-or-later.
- Also needs conductor-surface preparation and port assignment.

Phase 5 plan (partially complete):

1. Build a PCB conductor-solid exporter (net-aware padded/track/plane/via
   geometry) with units and coordinate checks.
2. FastHenry2 now supports a user-entered U-loop; extend it to board-derived
   loops/parallel traces.
3. Add FasterCap with a controlled surface/panel mesher.
4. Validate against analytical parallel-plate, microstrip/stripline and loop
   cases before exposing on arbitrary boards.
5. Keep executables external and version-pinned; record exact run inputs.

No parasitic result is available in 0.1.0.

## 6. Electromagnetic and switching analysis

- **openEMS** is the most mature reasonably accessible external FDTD option
  (GPL-3.0-or-later, Linux/Windows, Python/Octave). It requires substantial
  geometry excitation/port setup and field post-processing.
- **Palace** (Apache-2.0) is a strong FEM option for eigenmodes/frequency
  sweeps and extraction, but MPI/build/GPU installation is heavy. More suitable
  as an optional advanced engine.
- **kicad-em-fdtd** (MIT) is an interesting 2026 prototype with Vulkan FDTD,
  animated results and S11, but the reviewed README says macOS Apple Silicon
  only, plugin untested, Linux later, and no measurement validation yet. Monitor
  it; do not depend on it for 0.1.x.
- KiCad’s own GUI IPC and `kicad-em-fdtd` share a constraint: neither should be
  required for basic import/viewing.

Phase 6 will first define **what physical question** each view answers:
switching-loop inductance/coupling, near-field at a frequency, crosstalk, or
return discontinuity. A DC current-density map must be labelled as such, not as
EMI compliance.

## 7. Proposed orchestration contract

The current slice adds `cs-analysis` with direct typed APIs for the thermal,
signal, component-intelligence, operating-profile and loss models. The broader
normalized contract below remains the target for higher-fidelity external
engines, progress/cancellation, persistence and reporting:

```text
OperatingProfile
  ├─ input/output voltage, load current, power, switching frequency, duty
  ├─ ambient/cooling/airflow, operating mode, transient cases
  └─ source/provenance per field

AnalysisRequest
  ├─ capability (thermal/current/parasitic/em/electrical-loss)
  ├─ selected nets/components
  ├─ operating profile
  └─ solver settings / requested outputs

AnalysisReadiness
  ├─ Ready | NeedsInput(reason) | Unavailable(reason)
  └─ required geometry, materials, operating conditions, models, external tool

SimulationEngine
  ├─ id(), display_name(), version_probe()
  ├─ assess(request) -> Readiness
  ├─ prepare(run_context, request) -> PreparedRun
  ├─ run(run_context, PreparedRun) -> Result<RawOutputs>
  └─ normalize(material_properties, raw) -> NormalizedResults

RunContext
  ├─ temp working directory, log sink, progress channel
  ├─ cancellation flag, timeout
  └─ tool executable/version/environment
```

Every normalized result must carry provenance kind, units, associated geometry
IDs/nets/components, solver version/configuration and assumptions. Caches key
on project+geometry hash, operating profile, solver version and configuration.

## 8. Validation gates

### Thermal

- 1D slab / fin analytical cases.
- Isolated package on a copper plane vs closed-form spreading estimate.
- Compare with published measured board cases.
- Ensure junction vs case vs board surface are not conflated.

### Signal integrity (first slice)

- Match the published microstrip worked example (50 Ω / εeff 3.27).
- Matched source/load: no reflections and the expected half-step.
- Open load with matched source: the incident step doubles at the load.
- Mismatched ends converge to the DC resistive divider.
- Reject electrically short/slow-edge cases that need a lumped model.
- Extract outer-layer geometry from stackup and reference fills; flag partial
  reference coverage and block coverage below 50 %.
- Compare lossy/coupled/full-wave results against independent references only
  when those engines are added; do not label this slice as eye/crosstalk or
  sign-off analysis.

### Current/return path

- Resistor network with known currents.
- Uniform strip/plane sheet resistance and via conductance checks.
- Current conservation and voltage-drop sign checks.
- A board case with a known plane split/return discontinuity.

### Parasitics

- Parallel plate capacitance analytic case.
- Loop inductance analytic case.
- Stripline/microstrip cross-sections against standard formulas under documented
  assumptions.

### EM

- Free-space/planar near-field sanity checks, frequency sweep cross-solver
  comparison where possible, and measurement only once a suitable board/antenna
  case exists.

No phase is “supported” merely because a solver exits with code 0.

## 9. What the current snapshot actually does

The current analysis/power slice is active. The built-in models have no
external solver dependency; optional KiTherm 3D thermal runs and FastHenry
U-loop extraction use installed external stacks:

- **Thermal:** a steady-state 2D finite-volume board-plane solver with
  top/bottom convection, stackup copper coverage, component/footprint heat-source
  inputs, readiness/blocker checks, warnings, iterations/residual, 2D/3D
  heatmaps and a numeric summary. It explicitly excludes junction/package/case
  temperatures, radiation, airflow/CFD, transient heating, vertical via
  conduction and 3D spreading.
- **KiTherm 3D thermal (optional external):** a `cs-engines` adapter probes
  KiTherm, runs `init`/`sources`/`run` on a temporary board copy with Gmsh and
  KiTherm's SPARTA/SciPy solver, maps ambient/top-bottom convection/powers and
  parses source temperatures, power balance, energy error, mesh counts and
  solver provenance. SGP40 validation used KiTherm v0.3.0, Gmsh 4.15.2 and
  SPARTA 0.3.9 GPU. Elmer selection, radiation/airflow/transient, cancellation
  and retained run workspaces are not implemented.
- **DC current distribution:** a first-party per-layer sheet-current solver on
  one selected net, with actual tracks/pads/filled zones/vias, plated barrels,
  stackup copper layer positions, explicit source/sink currents,
  Jacobi-preconditioned sparse CG, voltage drop/resistance, in-plane and barrel
  loss, per-cell/per-layer density and a selectable-layer 2D overlay. It is DC
  only and excludes skin/proximity, inductance, switching transients, component
  pins/solder, netless copper graphics and drill-hole removal.
- **FastHenry loop / RLC switching:** an optional external FastHenry CLI adapter
  runs a user-entered U-loop deck and parses R/X/L; the first-party RLC step
  model turns L/R plus user capacitance into damping/ringing/overshoot metrics.
  Board-copper FastHenry mapping, coupling, FasterCap and openEMS are absent.
- **Signal integrity:** selected-net outer-layer microstrip or inner-layer
  centered-stripline extraction from the stackup (microstrip is zero-thickness;
  stripline uses total reference separation and thickness-weighted εr;
  reference coverage checks) and an ideal lossless transmission-line step
  response with source/load reflections and a finite-rise edge. A single
  symmetric coupled-microstrip aggressor/victim pair gets a Hammerstad–Jensen
  even/odd modal estimate from the nearest parallel edge spacing (coupling
  coefficient, modal impedances, εeff and delays), plus a user-set first-order
  attenuation estimate (skin-depth/surface resistance conductor loss and
  standard dielectric attenuation). NEXT/FEXT crosstalk voltages,
  stripline/coplanar/multi-aggressor coupling, surface roughness,
  finite-thickness/edge-current corrections, conductor thickness/surface
  finish in microstrip, dispersion, branch/stub topology, eye diagrams and
  full-wave extraction are not implemented.
- **Power project understanding and losses:** schematic symbols/properties, BOM
  CSV/TSV/XLSX rows and optional KiCad `kicad-cli` netlist connectivity are
  reconciled into a provenance-labelled component/net graph. Supported
  four-switch buck-boost and synchronous buck/boost stages are recognized from
  actual switch-node connectivity; component-mix hints remain the fallback.
  Ideal-CCM operating-point estimates feed empty loss-current fields, while
  operating profiles and first-order loss models feed a loss-to-thermal
  action; LTspice text/CSV V×I assignment is supported. Local user-selected
  PDF datasheet text can be read as reference material through optional
  `pdftotext`, but online datasheet content, provider lookups, OCR, a
  persistent component DB, additional topologies and advanced
  temperature-aware/ripple-aware models are not implemented.
- Most built-in UI/CLI analyses are main-thread computations with typed errors
  and readiness blockers; DC current distribution, FastHenry loop and KiTherm
  run on background threads with stale-input rejection, but without
  cancellation. The generic external-adapter contract, progress, persistent run
  records and caches remain future work.

The microstrip equations are the common zero-thickness Hammerstad–Jensen
design approximations, checked against the published worked example in
[NovaSolver's SI PCB design article](https://novasolver.jp/zh/electromagnetic/signal-integrity/si-pcb-design.html)
(FR-4, εr = 4.3, h = 0.2 mm, W = 0.392 mm → 50.0 Ω, εeff = 3.27). These are a
first-order estimate, not a full-wave extraction. See
[docs/VALIDATION.md](docs/VALIDATION.md) for the exact test cases.

The stripline path uses the common IPC/NI centered-stripline expression with
total reference separation and signal copper thickness, and is checked against
the 4-layer fixture's In1 line; asymmetric spacing is warned about rather than
field-solved.

The remaining capabilities described above (external solvers, AC/field-level
current-density, parasitics and EM) are still design targets.

## 10. Optional AI assistance

AI is not a simulation engine and is not on any numerical path. The
off-by-default Revision Lab assistant runs a user-supplied command with the
session report and a review request on stdin, captures text from stdout, and
labels it advisory. No provider, model, API key or network client is bundled,
and output is excluded from the engineering report and never read by a solver.
The adapter has a timeout and explicit spawn/write/exit errors. `ollama` is
installed in the validation environment but has no local model/server, so no
actual model response was tested; the command plumbing was checked with `cat`.

## 11. References

- KiTherm: <https://github.com/samerps/KiTherm>
- KiThermal: <https://github.com/Fanefo/kicad-thermal>
- KiPI: <https://github.com/hemalchevli/KiPI>
- FastHenry2: <https://github.com/ediloren/FastHenry2>
- FasterCap: <https://github.com/ediloren/FasterCap>
- FastFieldSolvers downloads: <https://www.fastfieldsolvers.com/dwnld02.htm>
- openEMS: <https://github.com/thliebig/openEMS-Project>
- Palace: <https://github.com/awslabs/palace>
- kicad-em-fdtd: <https://github.com/zrecore/kicad-em-fdtd>
- Elmer licensing: <https://www.elmerfem.org/blog/license/>
- VTK / ParaView: <https://vtk.org/> / <https://www.paraview.org/>
- Hammerstad, E. and Jensen, Ø., "Accurate Models for Microstrip
  Computer-Aided Design," IEEE MTT-S International Microwave Symposium Digest,
  1980, pp. 407–409.
- NovaSolver, SI-compatible PCB design article and worked microstrip example:
  <https://novasolver.jp/zh/electromagnetic/signal-integrity/si-pcb-design.html>
- KiCad file format and IPC API:
  <https://dev-docs.kicad.org/en/file-formats/sexpr-pcb/> /
  <https://dev-docs.kicad.org/en/apis-and-binding/ipc-api/for-addon-developers/>
