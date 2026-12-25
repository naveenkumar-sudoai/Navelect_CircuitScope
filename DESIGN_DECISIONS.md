# Design Decisions

> Architecture decision records for the 0.1.0 foundation. Status values:
> Accepted / Accepted (revisit) / Open.

## ADR-0001 — Native Rust with egui/eframe and a custom wgpu renderer

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** CircuitScope needs a professional dense workbench, a high-quality
2D engineering canvas, a real 3D board viewport, and future solver-result
meshes/volumes. Candidates included egui, iced, Slint, Bevy, Tauri and
VTK/ParaView.

**Decision:** Use `eframe`/`egui` 0.38 for the workbench and a custom `wgpu`
offscreen renderer for 3D. Do not use a webview or embed VTK for 0.1.0.

**Reasons:** permissive licence, direct Rust/native integration, immediate-mode
panels, custom painter for overlays, custom GPU depth/MSAA, a single rendering
stack for future field meshes. Tauri adds a webview/JS boundary; iced/Slint
make custom 3D integration less direct; Bevy is heavier than a CAD UI needs;
VTK is a large C++ dependency for the current scope.

**Consequences:** We must manage egui API churn and build our own panel
chrome/selection overlays; visual verification via screenshots is required.

## ADR-0002 — Direct S-expression importer, no running KiCad

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** KiCad offers an IPC API (KiCad 9+), Python SWIG (`pcbnew`) and
`kicad-cli`. KiCad 9/10 IPC requires a running GUI; headless IPC is a KiCad 11
feature. Requiring KiCad would exclude users who only want to analyse a board.

**Decision:** Read `.kicad_pcb` (and resolve `.kicad_pro`/folder/schematic/BOM
paths) directly with a general S-expression parser. Use KiCad documentation and
real files for compatibility tests. Do not embed/copy KiCad code. Consider
`kicad-cli` only as an optional later helper for exports.

**Consequences:** We own parser compatibility as KiCad evolves. Unknown
constructs must be reported. We can run headless and offline. KiCad-generated
schematic/BOM semantic import still has to be built in Phase 2.

## ADR-0003 — Own domain model; do not bind to young ECAD crates yet

**Status:** Accepted (revisit)  
**Date:** 2026-12-24

**Context:** New Rust crates such as `kicad-tools-rust`/`ecad-model`/
`pcb-scene3d` and `kiutils-rs` appeared in late 2026. They may overlap with our
importer/rendering needs but have little adoption and offer no long-term
compatibility guarantee.

**Decision:** Keep `cs-core` as our stable, tested physical model and build the
importer ourselves. Evaluate those crates later for specific pieces (e.g. STEP
loading) if they mature and their licenses fit.

**Consequences:** More implementation work now, but no third-party ABI lock-in
and full control of validation/provenance.

## ADR-0004 — KiCad Y-down board coordinates; 3D conversion at render boundary

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** KiCad files use millimetres, X right, Y down. 3D engines normally
use Y-up/Z-up. Footprint rotations and back-side placement are easy to get
wrong when converting during import.

**Decision:** Keep board model coordinates in KiCad convention. Implement the
KiCad rotation matrix explicitly. Convert to the 3D frame `(x, -y, z_centered)`
only when building meshes, cameras and picking rays. Use `f64` in model
geometry and `f32` at the GPU boundary.

**Consequences:** Imported values are directly comparable with KiCad files.
2D rendering uses coordinates directly; 3D code must consistently flip Y.
We retain a specific regression test and optional real-board connectivity
check for footprint placement.

## ADR-0005 — Back-side footprint local geometry is not mirrored a second time

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** Documentation and snippets conflict on whether to apply an
additional mirror for bottom footprints. A wrong mirror makes every bottom
pad miss its copper.

**Decision:** Rotate/translate stored child coordinates with the footprint
frame, no extra mirror. Validate against pad-to-same-net-track/via proximity
on real boards (SGP40, sneaky_assistant, Chill_vandu).

**Consequences:** Bottom footprints, including connectors and SMD passives,
line up with tracks in 2D/3D. If a future KiCad format store children in a
different frame, add a version-aware transform with tests rather than a global
mirror.

## ADR-0006 — Copper pours are legibility-tinted; layer stack shows full colour

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** Ground/power pours cover most of a real board. Drawing them at
full copper saturation hides traces, pads and silkscreen and makes the board a
solid orange sheet.

**Decision:** Mix pours with the substrate at moderate opacity in 2D and
darken/tint them in the assembled 3D view. In exploded stack mode, show copper
at its full layer colour so each layer remains distinguishable. Derive this
from imported geometry; do not draw fake traces/copper.

**Consequences:** Views are readable and still geometrically truthful. The
substrate/tint is a deliberate visual style, not a manufactured solder-mask
simulation; document it in the UI/docs.

## ADR-0007 — 3D offscreen rendering instead of drawing into egui's pass

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** egui's main render pass has no depth buffer, so direct 3D draws
cannot robustly occlude or anti-alias complex boards.

**Decision:** Use an `egui_wgpu::CallbackTrait`. In `prepare`, create/retain an
offscreen RGBA8 sRGB + Depth32Float target (MSAA x4 when supported) and render
the board. Resolve and composite it in `paint` with a minimal fullscreen
pipeline. Camera fitting and overlay projection use the same camera.

**Consequences:** Proper depth/MSAA; renderer is reusable for future solver
geometry. Requires target resize/texture recreation and careful wgpu validation
(depth format must match shared passes).

## ADR-0008 — Honest package envelopes until STEP/VRML is implemented

**Status:** Accepted (temporary)  
**Date:** 2026-12-24

**Context:** Many components reference `.step`/`.wrl` models. STEP tessellation
is a major geometry subsystem; using a fake precise-looking model or silently
ignoring models is misleading.

**Decision:** For 0.1.0, render clearly-marked package envelopes from
`F.Fab`/`B.Fab` bounds (or footprint bounds) with heights estimated from
package type. Show model paths and an explicit "not tessellated" notice in the
inspector and board overview. Do not use envelope size/height as solver or
datasheet input.

**Consequences:** Good navigation visuals, no false mechanical/thermal
accuracy. The next owner must replace this with real model tessellation or an
explicitly narrow model-format support statement.

## ADR-0009 — Structural findings are not electrical DRC

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** Users may expect a PCB tool to declare clearance/DRC correctness.
A partial geometry check is not sign-off.

**Decision:** Validate only unambiguous structural facts at import; mark
findings with severity and item handles; add an explicit info finding saying
the checks are not KiCad DRC/electrical sign-off. Importer gaps (custom pads,
missing fills, unresolved nets) are surfaced, not hidden.

**Consequences:** Some bad electrical designs can look structurally clean;
that is clearly labelled. Future DRC integration must be a separate
KiCad/solver-backed phase with its own provenance.

## ADR-0010 — GPL/AGPL solvers must remain external optional adapters

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** Strong candidates include GPL/AGPL tools (KiTherm/Gmsh/SPARTA,
KiPI, openEMS). The application license is not selected. Linking/copying these
would impose obligations the product owner has not agreed to. Some tools also
pull non-open-source meshers (e.g. KiPI's Triangle).

**Decision:** Do not copy their code. Design adapters around installed external
processes, with no default bundling. Record tool/version/licenses in run
metadata. Legal review is required before distribution. Prefer permissive
implementations where feasible, but do not compromise validation.

**Consequences:** Solver installation becomes a user/system dependency for
optional analyses. We must implement robust detection/readiness/error messages
and cannot promise “batteries included” solver binaries yet.

## ADR-0011 — AI is optional and never in the numerical path

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** The product must work without API keys, subscriptions or internet.
LLMs can summarise/explain but must not calculate or invent engineering data.

**Decision:** No AI dependency in 0.1.0. Future AI features must reference
stored analysis data with citations and only explain/suggest; they cannot
produce solver values or hide assumptions. The UI must remain functional if no
provider is configured.

**Consequences:** Engineering trust and offline operation remain. Future AI
integration must be a separate optional module/provider with explicit
provenance.

## ADR-0012 — Bundle OFL fonts and generate application icon locally

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** A premium UI needs consistent typography across platforms, and
font licensing must be explicit.

**Decision:** Bundle Inter and JetBrains Mono under SIL OFL 1.1 with license
texts. Use procedural branding/logo and a locally generated icon; no
third-party visual assets without attribution.

**Consequences:** Reproducible UI type; slightly larger binary; must retain
OFL notices.

## ADR-0013 — Automation/QA flags are part of the CLI

**Status:** Accepted (revisit)  
**Date:** 2026-12-24

**Context:** Visual verification and reproducible view links need a way to
start with a specific side, scene, camera preset or selected item without
simulating GUI clicks.

**Decision:** Support `--side`, `--scene`, `--preset`, `--select` and
`--screenshot` along with `--view`. Selection spec syntax is documented in
`--help`.

**Consequences:** Useful for QA, scripts and deep links. These flags expand the
CLI surface and must be kept compatible; keep them thin wrappers over the same
Document operations as the UI.

## ADR-0014 — In-house steady-state board-plane thermal solver for the first analysis slice

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** The long-term thermal candidate is KiTherm (GPL/AGPL external
process), but the product needs an immediate, offline, license-safe estimate
and a way to validate the board geometry/stackup, readiness and overlay
workflow. A full 3D CFD/radiation/package model is not feasible in the first
analysis slice.

**Decision:** Implement a first-party 2D finite-volume solver in
`cs-analysis`: steady-state conduction in the board plane, top/bottom
convection, cell copper coverage from imported copper/stackup data, heat
sources distributed by component/footprint bounds, sparse PCG solving and
typed readiness/errors/results. Expose the result only through the
UI-independent engine APIs and the Analyze workspace. Keep KiTherm (or an
equivalent external full-3D solver) as a future optional adapter.

**Consequences:** Immediate offline analysis with no new external dependency
or licensing constraint; analytical balance tests and a real-board check are
possible. The model does not report junction/package/case temperatures,
radiation, airflow, vertical via conduction or transient heating. It is a
board-plane estimate and must stay labeled as such; extending it requires new
validation, not just UI changes.

## ADR-0015 — First-order outer-layer microstrip and lossless-line signal integrity

**Status:** Accepted  
**Date:** 2026-12-24

**Context:** Full-wave/coupled extraction is a later solver problem, but users
need immediate feedback on trace impedance, delay and gross reflections from
real stackup/routing data. A lossless line is enough to demonstrate and
validate reflection behavior; it is not an eye/crosstalk tool.

**Decision:** Implement selected-net outer-layer microstrip extraction using
the nearest inward copper reference, stackup dielectric thickness/permittivity
and classic zero-thickness Hammerstad–Jensen design approximations. Check
reference plane coverage; block coverage below 50 % and warn for partial
coverage. Simulate an ideal lossless step response with user source/load
impedances and rise time, including reflection coefficients and sampled
source/load waveforms; render it with a scrubbable/animated analysis panel.
Reject inner-layer stripline explicitly for now.

**Consequences:** Fast, offline, inspectable results with no external solver;
geometry is tied to imported copper and stackup, and limitations are visible.
Results ignore conductor thickness, solder mask, coplanar coupling,
dispersion, conductor/dielectric loss, branch/stub topology, crosstalk and
full-wave effects. Partial reference coverage produces a first-order estimate
with a warning, not a validated interconnect model. Future lossy/stripline/
full-wave work must keep the explicit-model boundaries and add independent
validation.

## ADR-0016 — Power-component intelligence and first-order loss-to-thermal handoff

**Status:** Accepted<br>
**Date:** 2026-12-25

**Note:** the connectivity/topology/operating-point parts of this record are
extended by ADR-0017; the provenance, loss-model and loss-to-thermal decisions
remain in force.

**Context:** The product needs to move from board geometry to power-electronics
understanding: identify parts, operating conditions and component losses, then
feed a coherent case into thermal analysis. Full schematic connectivity,
datasheet retrieval and a persistent component database are not available in
this slice, so a component/class/topology claim can easily overstate what is
known. The implementation must stay useful offline and must not invent rated
currents, datasheet parameters or topology.

**Decision:** Add schematic symbol/property import and CSV/TSV/XLSX BOM import
to `cs-kicad`; reconcile those sources with board footprints in `cs-analysis`
by reference with field-level provenance, conflict/missing warnings and
classification confidence. Emit power-topology hypotheses only from component
mix/metadata, label them as requiring confirmation, and do not derive currents
or losses from them. Add session-only operating profiles whose electrical
values start empty, first-order component loss models with explicit
manual/model/LTspice source labels and partial-result warnings, LTspice
text/CSV parsing with signed trapezoidal average V×I, and a Power Analysis
workspace. The loss-to-thermal action replaces all board-part thermal powers
and ambient with one selected profile's mapped losses, switches to Thermal and
solves; unmapped entries are reported, not silently dropped. Keep external
solvers out of this slice.

**Consequences:** Users get immediate, inspectable, offline project
understanding and a reproducible loss-to-thermal path without new engine
licensing. Because connectivity is absent, topology hints and component
classes must remain visibly heuristic until schematic-net extraction is
implemented; BOM discovery is root-only and profiles/loss entries are not
persisted. Later datasheet/provider work must preserve per-field provenance
and confirmation rules, and later connectivity work should replace the
component-mix topology heuristics rather than silently reinterpreting them.

## ADR-0017 — Use KiCad's netlister for connectivity; constrain topology and operating-point inference

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** A reliable schematic netlist is a prerequisite for meaningful
topology recognition and circuit currents. Reconstructing every KiCad
hierarchical/bus/power-symbol/net-label rule natively would duplicate a large
CAD engine. At the same time, reference-prefix classes and component-mix hints
cannot support numerical operating-point claims. Any connectivity and
operating-point layer must remain optional, auditable and honest when data are
missing.

**Decision:** Use KiCad's own `kicad-cli sch export netlist --format
kicadsexpr` as an optional external process, with `CIRCUITSCOPE_KICAD_CLI`
override and root-schematic resolution. Parse the netlist into a real
component/net/pin graph and attach pin/net connections to inventory records.
Recognize a deliberately limited set of complementary MOSFET/IGBT power
stages from actual switch-node connectivity (four-switch buck-boost,
synchronous buck/boost; explicit unresolved/dual-half-bridge cases), never from
reference prefixes alone. Derive ideal-CCM duty, terminal/inductor/switch
currents and edge-capacitor-bank RMS from user-supplied terminal conditions and
the recognized stage; expose assumptions/partial results and refuse transition
mode, ripple, parallel-device ambiguity and unsupported topologies. Current-fill
operations may only write empty current fields in model-estimated loss entries
and must preserve manual, LTspice and non-zero overrides.

**Consequences:** CircuitScope gains real connectivity and credible topology
for supported designs without a second CAD implementation, at the cost of an
optional `kicad-cli` dependency and a narrower topology set. The ideal-CCM
operating point is a first-order estimate, not a circuit simulator; future
ripple, transition-mode, datasheet and rating-aware work must extend it through
explicit models and validation rather than silent assumptions. If a native
netlister is added later, the existing netlist graph and provenance/readiness
contracts remain the interface.

## ADR-0018 — Optional KiTherm 3D thermal adapter in a separate external-process crate

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** The first-party 2D board-plane thermal model is deliberately
narrow and does not represent component bodies, vias, 3D spreading or package
paths. KiTherm is installed in the target environment and can run headlessly
with Gmsh and a solver (SPARTA or SciPy). It is GPL-3.0-or-later, SPARTA is
AGPL-3.0, and its project files and meshes are large. The application must not
modify the user's KiCad project or pretend a solver ran when it is unavailable.

**Decision:** Add a UI-independent `cs-engines` crate. Its KiTherm adapter
probes the tool with `env --json`, runs only when Gmsh and a solver are
available, and works on a private temporary copy of the board. It maps only the
current component heat powers, ambient temperature and fixed top/bottom
convection into a KiTherm project, invokes `init`/`sources`/`run` through the
CLI, parses the result and solver statistics into typed values, and discards the
temporary workspace. The Thermal panel exposes explicit Check/Run controls;
the run uses a background thread and stale-input results are discarded. The
adapter does not select Elmer, radiation/airflow/transient options, adaptive
meshing or sweeps; those remain future work.

**Consequences:** CircuitScope now performs genuine 3D steady-state thermal
runs without linking GPL/AGPL code, at the cost of requiring the external
KiTherm stack and accepting its own material/mesh/package assumptions. KiTherm
results are source/body temperatures, not automatically a datasheet junction
temperature or sign-off. Cancellation, retained run workspaces and a generic
external-adapter contract remain outstanding. The SGP40 validation and the
2D/3D difference are documented in `docs/VALIDATION.md`.

## ADR-0019 — First-party per-layer DC sheet-current engine and Power Integrity workspace

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** A lumped resistor or a single “trace width” estimate would not
show current sharing, plane spreading, via bottlenecks or voltage drop. KiPI
is a close workflow reference, but it is alpha, GPL-3.0-or-later and depends on
the Triangle mesher, whose terms prevent blind redistribution. The product
needs a controllable first-party DC model that uses actual selected-net
geometry and stackup, while keeping AC/field solvers as future work.

**Decision:** Implement `cs-analysis::current` as a per-layer resistive-sheet
finite-volume network. For one selected net it rasterizes tracks, pads, filled
zones and vias, computes harmonic in-plane cell conductances, adds plated via
and through-hole-pad barrel resistances using copper-layer center distances
from the stackup, applies prescribed source/sink terminal currents, and solves
the sparse Laplacian with Jacobi-preconditioned conjugate gradients. The
public request supports signed balanced multi-terminal injections; the
app/CLI currently exposes one source and one sink. Results include terminal
voltages, drop/resistance, layer and barrel loss, per-cell/per-layer current
density, maxima and explicit excluded-island diagnostics. The UI adds a
Power Integrity workspace with a background solve and selectable-layer 2D
overlay. Netless copper graphics, drill holes in the in-plane sheet, component
pins/solder, AC/skin/proximity effects, inductance, transients and 3D density
rendering are explicitly outside this model.

**Consequences:** CircuitScope can now compare copper paths, voltage drop,
current density and multilayer sharing from actual net geometry without
linking an external current solver. The analytic straight-trace and through-via
tests and SGP40 `/VCC`/`GND` runs are recorded in `docs/VALIDATION.md`. The
model is not sign-off quality, cannot cancel an in-flight solve, and still needs
multi-terminal UI, AC/transient and independent field-solver validation.

## ADR-0020 — User-entered FastHenry U-loop and lumped RLC ringing, no fake coupling/EM

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** The product needs switching-loop inductance/resistance and
overshoot/ringing guidance. FastHenry2 is installed and can solve quasi-static
loop R/L headlessly. Mapping actual board copper, component bodies, zones and
ports into a valid conductor-solid deck is a larger geometry problem not yet
solved. FasterCap and openEMS are not installed, and an aggressor/victim
coupling model would need a validated coupled-line/field derivation. The UI
must not imply a board extraction or EM simulation that did not run.

**Decision:** Add a `cs-engines::fasthenry` adapter for a user-entered
U-shaped rectangular loop (length, width, conductor cross-section, frequency,
conductivity, filament subdivisions) on a private temporary deck, parsing
`Zc.mat` for R/X/L with solver/mesh provenance. Add a first-party
`cs-analysis::switching` lumped series-R-L-C step model for damping, ringing,
overshoot, peak and settling, requiring user capacitance. Add a Switching & EM
workspace that labels the loop as user-entered, exposes FastHenry readiness
and background execution, can copy loop R/L into the RLC fields, and explicitly
states that coupling, FasterCap and openEMS are not integrated. Do not expose
any coupling or full-wave numbers until such an engine is validated.

**Consequences:** CircuitScope now has a genuine external FastHenry loop
extraction and tested RLC ringing analytics without fabricating board-specific
parasitics or EM results. Board-copper-to-FastHenry mapping, FasterCap/openEMS
integration, coupling and 3D/field visualization remain outstanding. FastHenry
stays external because its upstream license file is missing; Nixpkgs packages
it as LGPL-2.0-only.

## ADR-0021 — Structural Revision Lab, session Markdown report and six-workspace navigation

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** The analysis results need a reviewable lifecycle without turning
the application into a database or a full geometry diff tool. A revision
comparison should identify design changes without modifying either project, and
an engineering report must preserve the distinction between solved results,
not-run analyses and model limitations. The Analyze tab had grown by adding
Power Integrity and Switching & EM modes; a clearer workspace navigation was
needed while keeping PCB inspection.

**Decision:** Add a deterministic `BoardRevision` summary and an FNV-1a summary
fingerprint (explicitly not cryptographic) in `cs-analysis::revision`, with
component/net/stackup/metadata/count diffs. Add a Revision Lab that loads a
baseline `.kicad_pcb` without editing it (background import in the UI,
synchronous on CLI startup) and keeps the baseline in session state. Add a
Markdown report renderer in `cs-app::report` that includes the board,
inventory, power/profile/loss context, revision diff and every currently held
analysis result, with explicit "not run" labels and assumptions/warnings; CLI
`--analysis revision`, `--baseline` and `--report` expose the same path.
Reorganize the Analyze navigation into a two-column six-workspace grid
(Power Analysis, Thermal, Power Integrity, Switching & EM, Signal Integrity,
Revision Lab) and retain Layers/Parts/Nets/Issues.

**Consequences:** Revision comparison and session reports are usable without
adding persistence, report formats or dependencies beyond existing UI crates.
Baselines are not persisted, the comparison is structural/summary-level, and
reports are Markdown-only and not sign-off. HTML/PDF/CSV/JSON, segment-level
geometry/electrical diffs and cross-session baselines remain future work.

## ADR-0022 — Local datasheet text extraction remains reference-only

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** The product needs datasheet handling without silently turning
unverified PDF content into solver inputs, and without requiring network
providers or API keys. A local PDF may contain ratings and conditions that the
user must interpret, and scanned PDFs may have no selectable text. The
external `pdftotext` tool is available on the development machine but is not
part of the Rust build.

**Decision:** Add `cs-engines::datasheet`, which probes Poppler `pdftotext` and
extracts selectable text from a user-selected local PDF with tool/version,
counts, timing, truncation and empty-text warnings. Expose it through a
component-scoped Power workspace reader with background file-dialog extraction
and a blocking `--datasheet` startup path. Include only the reference metadata
(path, tool/version, counts) in the Markdown report, not the full text.
Extracted text is never passed to a numerical solver; no OCR, provider lookup,
persistent cache or automatic rating/parameter extraction is added.

**Consequences:** Users can search local datasheet text without network
dependencies or bundled PDF code. The reader is a reference viewer, not a
part-selection or rating engine, and scanned/layout-heavy PDFs may extract
poorly. Provider adapters, OCR, caching and datasheet-grounded operating-point
models remain future work.

## ADR-0023 — Optional AI is an external advisory command with no numerical authority

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** AI may help explain reports or suggest what to verify, but it must
never invent component ratings, solver results or physical values. Bundling a
provider would add network/credential/model dependencies and age quickly. The
platform is Linux-first and can run user-installed local-model CLIs.

**Decision:** Add an off-by-default `cs-engines::ai` adapter that runs a
user-supplied command with the prompt on stdin and captures stdout/stderr,
with a timeout and bounded output. In Revision Lab, the user can request a
review of the current Markdown report; the request includes explicit advisory
instructions and the report as untrusted context. Output is displayed under a
clear non-authoritative label, is excluded from the engineering report and is
never written into any analysis input, solver result or report generator. No
provider, model, API key or network client is bundled, and commands are split
on whitespace without a shell.

**Consequences:** The product remains fully functional offline and without
AI. Users must configure their own command and are responsible for its
permissions and any network access it performs. Actual model quality,
prompt-injection resistance and provider-specific setup are not validated by
this change.

## ADR-0024 — Inner-layer stripline uses a centered-strip approximation

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** Inner-layer signal nets were explicitly rejected by the SI
feature even though the stackup and reference-plane data needed for a
first-order estimate are already imported. A full asymmetric field solver is
out of scope, but silently refusing all inner-layer nets is less useful than a
clearly limited model. The same ideal lossless line and termination inputs
should drive the step response.

**Decision:** Add `extract_stripline` and a dispatcher for outer/inner copper
layers. For an inner layer, use the nearest copper layers above and below as
references, compute their dielectric properties, set `b = h_above + T +
h_below`, use the thickness-weighted average εr, and apply the common IPC/NI
centered-stripline expression. Warn when the two sides differ in spacing or
permittivity, when copper thickness is missing, or when reference coverage is
partial. Both reference planes must meet the same coverage threshold as the
microstrip model. The ideal lossless step response and user termination inputs
remain unchanged. A 4-layer KiCad fixture and unit tests exercise real import
plus extraction.

**Consequences:** Inner-layer nets now produce a first-order stripline result
instead of an explicit block. The model assumes a centered strip and
homogeneous dielectric; asymmetric stackups are approximated and warned about.
Conductor/dielectric loss, dispersion, coupling, crosstalk and full-wave
validation remain absent.

## ADR-0025 — Aggressor/victim coupling is a modal microstrip estimate, not a crosstalk voltage

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** Coupling is an explicit SI goal, but a NEXT/FEXT transient,
multi-conductor field solution and eye diagram are much larger features. The
board already carries track geometry and stackup data that can support a
first-order symmetric coupled-microstrip modal estimate. Guaranteeing a
crosstalk voltage would require termination, length, modal delay and
multi-conductor assumptions that are not yet validated.

**Decision:** Implement the Hammerstad–Jensen symmetric coupled-microstrip
even/odd modal formulas. For one aggressor/victim pair on one outer microstrip
layer, extract the nearest nearly-parallel edge spacing from track segments,
compute Z0e/Z0o, the coupling coefficient, system/common/differential
impedances and modal εeff/delays, and expose them in the SI workspace, report
and `--coupling-aggressor` startup path. Require the victim/aggressor pair to
be distinct, use the equal-width average and zero-thickness assumption, and
show explicit warnings for partial reference coverage, asymmetric widths or
out-of-range geometry. Do not compute a NEXT/FEXT voltage or accept stripline
coupling in this slice. Validate against the published Hammerstad–Jensen
alumina example (u=1, g=0.5, εr=10) and a real 2-layer fixture.

**Consequences:** Users can screen proximity coupling and modal impedance
without claiming crosstalk compliance. NEXT/FEXT voltages, stripline/coplanar
and multi-aggressor coupling, dispersion, vias, nonuniform spacing and
field-solver validation remain future work.

## ADR-0026 — First-order line attenuation at user-set material values

**Status:** Accepted<br>
**Date:** 2026-12-25

**Context:** The SI workspace now has microstrip/stripline geometry, an
ideal lossless step response and modal coupling, but no indication of how
lossy a route may be. A full lossy transient or field-solver extraction is a
larger feature, and stackup loss tangent is not reliably present in every
import. Users can still make a useful first-order loss estimate from an
explicit frequency, conductivity and dielectric loss tangent if the model
limits are visible.

**Decision:** Add `signal_loss` for microstrip/stripline lines. Use skin-depth
surface resistance and `alpha_c = R'/(2Z0)` with an explicit perimeter
approximation (`R' = Rs(1/W + 1/(W+2h))` microstrip, `1.5 Rs/W` stripline),
plus the standard microstrip filling-factor or homogeneous stripline
dielectric attenuation expression. Require user-set frequency, conductivity
and tanδ (defaults shown as assumptions), warn when copper thickness is
missing or below two skin depths, and report dB/mm and over-length values in
the SI panel and Markdown report. Do not claim a lossy transient, eye,
roughness, dispersion, radiation or field-solver result.

**Consequences:** Users can screen line loss versus frequency with visible
material assumptions. Surface roughness, finite-thickness/edge-current
corrections, dispersion, solder mask, vias/connectors, automatic stackup
loss-tangent/conductivity extraction and field-solver validation remain
future work.

## ADR-0027 — App-menu tool discovery and display-only PCB copper cleanup

**Status:** Accepted<br>
**Date:** 2026-12-26

**Context:** The installed FastHenry adapter reported "could not run
`fasthenry`" when the app was launched from the desktop because
`~/.local/bin` was not in the GUI session's PATH. Separately, the 3D view
appeared too dark, orbit dragging was slow, flat segment quads left gaps at
bends, the same split-route gaps appeared at 2D corners, and the small 6–20 µm
display-layer separations risked depth-buffer z-fighting. The clamped yaw/pitch
camera felt stuck from the bottom view, the B.Cu pour read near-black, and the
green default substrate made copper-pour clearances look like green halos
around every trace.

**Decision:** Add a shared `cs-engines::tool::resolve_tool` search covering
PATH, `XDG_BIN_HOME`, `$HOME/.local/bin`, `$HOME/bin` and common system
locations, while preserving `CIRCUITSCOPE_*` overrides. Use it in FastHenry,
KiTherm and pdftotext adapters, and auto-probe FastHenry when Switching & EM
first opens. For 2D and 3D display only, place a round join/cap disk at every
track vertex, increase board/copper display Z separations, raise shader
exposure/ambient/headlight/underside lighting and background/mask brightness,
reduce metallic diffuse attenuation, brighten the B.Cu pour tint, and replace
the green default substrate with neutral charcoal. Remove the extra 2D
highlight glow. Adopt a CAD-style free trackball: left, middle or right drag
orbits with roll around the camera's own axes, Shift-drag pans, and orbit drag
updates the camera directly. Increase the top panel height and add
project-title top padding.

**Consequences:** User-local tools work from the app menu and FastHenry is
ready without an extra click. The 2D/3D views have continuous copper corners
and a brighter, freely orbitable 3D scene without green pour-halo defaults;
boards with an explicit mask colour keep it. The display join disks, substrate
defaults and Z offsets are strictly visual; analysis continues to use the
imported board geometry. The resolver still requires explicit env overrides to be valid
executable paths.

## Open decisions

1. **Application licence** — currently `UNLICENSED` in Cargo metadata. Choose
   before public distribution.
2. **STEP/VRML strategy** — implement a native subset, integrate an external
   OpenCascade/assimp-style tool, or support only exported meshes? This must be
   decided before claiming “full 3D models”.
3. **Full-3D thermal solver distribution** — after the in-house 2D board-plane
   slice, choose between an external optional KiTherm adapter, accepting GPL
   obligations, or funding/building an alternative.
4. **Current-density solver** — own Rust/FEM implementation vs external
   open-source FEM and which mesh license.
5. **Signal-integrity depth** — how far to extend the own microstrip model
   (stripline/loss/coupling) before switching to a field solver.
6. **Project format** — JSON/zip format for saved analyses; how to store
   geometry caches, solver/model versions and result provenance.
7. **Windows/macOS packaging** — MSIX/NSIS and `.app`/notarisation choices.

## Rejected approaches

- **Single monolithic app file**: rejected; workspace/crates enforce
  separation.
- **Regex-based KiCad parsing**: rejected; fails on nested/unknown syntax and
  gives poor diagnostics.
- **Rendering 3D in egui's 2D painter**: rejected for depth/MSAA and future
  extensibility.
- **Generating heatmaps from fake data or guessed formulas**: rejected outright.
- **Presenting a board-plane thermal result as junction/case temperature or
  CFD**: rejected; package, radiation, airflow and 3D physics remain separate
  future work.
- **Presenting a lossless-microstrip step response as eye/crosstalk or
  full-wave extraction**: rejected; loss, coupling, dispersion and full-wave
  engines need their own models and validation.
- **Requiring KiCad/KiTherm to merely open a board**: rejected; import/viewing
  must stay offline and self-contained.
- **Bundling solvers/GPL binaries by default**: rejected pending a deliberate
  licensing decision.
- **Treating component-mix topology or reference-prefix classes as a confirmed
  netlist**: rejected; without schematic connectivity they remain labelled
  heuristics that require confirmation.
- **Inferring operating currents/losses from component ratings or silently
  overwriting conflicting BOM/schematic/board values**: rejected; missing
  inputs stay missing, and conflicts retain their sources.
