# Validation Log

**Snapshot:** 2026-12-25 · v0.1.0 power-analysis, current-distribution, switching-loop, revision, local-datasheet, optional-AI and coupled-microstrip preview<br>
**Environment:** Fedora Linux 44, Rust stable 1.101.0, `kicad-cli` 10.0.9,
optional KiTherm v0.3.0 + Gmsh 4.15.2 + SPARTA 0.3.9 (GPU), FastHenry 3.0.1,
Poppler `pdftotext` 26.01.0,
Mesa llvmpipe software Vulkan
(no hardware DRM device in the session).
FasterCap, openEMS and Elmer are not installed.
`ollama` is installed but no local model/server was available.

This log records what was actually verified for import, geometry, rendering,
interaction and the current first-order analysis/power slices. The thermal,
signal-integrity, DC-current, FastHenry/RLC, revision/report, local-datasheet,
optional-AI and power-loss checks below validate narrow models against
analytical cases, encoded examples and fixture/UI wiring; they are **not**
sign-off, measurement validation or full-physics solver validation.

## 1. Deterministic test suite

Command:

```bash
cargo test --workspace --locked
```

Result at the snapshot: **160 tests passed, 0 failed**.

Coverage by area:

- `cs-core`: geometry, arc reconstruction, rotation convention, polygon area,
  net summaries, shared pad geometry (6 tests).
- `cs-kicad` unit: S-expression comments, escapes/Unicode, nesting/error
  locations, outline stitching/open-chain handling, schematic/BOM CSV/XLSX
  parsing, designator ranges, netlist parsing and root-schematic selection
  (14 tests).
- `cs-kicad` integration: name-only KiCad 10 nets, legacy numeric nets, project
  folder discovery, malformed `.kicad_pro` non-blocking import, rejection of
  non-board files, optional real-board smoke/regression (6 tests).
- `cs-analysis`: thermal analytic/conservation/readiness cases (4 tests),
  microstrip/reflection/extraction/reference-coverage cases (10 tests),
  component inventory/connectivity (3 tests), connectivity topology
  recognition (3 tests), ideal-CCM operating point (6 tests), operating/loss
  (6 tests), LTspice waveform cases (6 tests) and DC current-distribution
  analytics/terminal handling (6 tests) plus RLC switching-ringing analytics
  (3 tests) and revision summary/diff cases (4 tests); the 14 signal tests
  include microstrip, stripline, fixture import, asymmetric-spacing and
  reflection cases, plus 6 coupled-microstrip modal/geometry cases and 2
  first-order loss cases.
- `cs-app`: polygon-with-holes/islands, pad shapes/rotation, 2D hit-testing,
  2D bottom-view coordinate round-trip, 3D ray-AABB and projected picking,
  scene generation for board/stack, visibility switching, selection/net
  highlight, automation selection specs, drop entry selection, thermal
  overlay/mode gating, selected-net resolution and signal-analysis wiring,
  Power Analysis state/loss application, waveform loading, power-startup
  options, thermal KiTherm request mapping, current-startup mapping, PI
  selection/request construction, background current solve and loss-to-thermal
  wiring, RLC workspace response tests and an opt-in background FastHenry
  run, report rendering/write, Revision Lab baseline import/diff and
  datasheet extraction, optional-AI review, coupling state and report loss
  rendering, camera ray/picking and free-trackball bottom-view tilt (45 tests).
- `cs-engines`: KiTherm duplicate-power/convention-boundary checks and opt-in
  real KiTherm run; FastHenry deck construction, `Zc.mat` parsing, invalid
  dimensions, the opt-in real U-loop run, and pdftotext probe/missing-file/
  extraction/truncation cases plus AI-command stdin/timeout/failure cases
  and shared tool-discovery cases (16 tests).
- binary/CLI: display, thermal, signal-integrity, power, waveform and Power
  Integrity/switching/revision option parsing, baseline/report/datasheet options, power
  operating conditions, current conditions and invalid-value rejection
  (11 tests).

The optional real-board test returns early if `CIRCUITSCOPE_REFERENCE_PCB` is
unset; the optional reference power-project test similarly uses
`CIRCUITSCOPE_REFERENCE_POWER_BOARD`, the KiTherm test uses
`CIRCUITSCOPE_KITHERM_TEST_BOARD`, the current-distribution test uses
`CIRCUITSCOPE_CURRENT_TEST_BOARD`, and the FastHenry loop test uses
`CIRCUITSCOPE_FASTHENRY_TEST=1`. They are included in the 160 count.

Tooling at the snapshot (isolated Rust stable 1.101.0 toolchain):

- `cargo fmt --all -- --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `RUSTFLAGS="-D warnings" cargo check --workspace` — clean.

## 2. Real KiCad board imports

Run:

```bash
CIRCUITSCOPE_REFERENCE_PCB=/path/to/board.kicad_pcb \
  cargo test -p circuitscope-kicad --test import_boards \
  imports_optional_real_board -- --nocapture
```

Observed:

| Project | Footprints | Pads | Tracks | Vias | Nets | Layers |
|---|---:|---:|---:|---:|---:|---:|
| SGP40-D-R4 | 15 | 35 | 80 | 5 | 5 | 2 |
| sneaky_assistant | 60 | 256 | 425 | 57 | 67 | 4 |
| Chill_vandu | 59 | 206 | 433 | 61 | 67 | 2 |
| 4-switch_buck_boost | 0 | 0 | 0 | 0 | 0 | 0 |

The 4-switch project file was a valid 79-byte empty placeholder. It imported
without error and produced an empty-board UI/finding state. Its populated
schematics (and, alongside the project for the inventory test, its XLSX BOM)
were subsequently parsed for the Power Analysis validation below; no geometry
was fabricated.

## 3. Connectivity regression metric

### What it checks

For each imported pad with a net, the test looks for same-net track endpoints
(on layers the pad has copper on) and same-net via centres. Pads with no such
candidate are skipped. If the nearest candidate is within 0.6 mm, the pad
counts as “connected” for this metric.

This catches footprint translation/mirror/rotation mistakes: a wrong mirror
generally moves pads far from their copper. It does **not** prove that all
tracks are complete, that nets are electrically correct or that analysis would
be accurate.

### Observed

| Project | Within 0.6 mm | Testable pads | Fraction |
|---|---:|---:|---:|
| SGP40-D-R4 | 26 | 35 | 74.3 % |
| sneaky_assistant | 155 | 232 | 66.8 % |
| Chill_vandu | 159 | 176 | 90.3 % |

The integration test asserts ≥ 55 % to catch gross geometry regressions. Pads
connected only through zones, copper graphics or midsegment contacts reduce
the fraction without implying an import error. The metric was introduced after
confirmed pad/mirror checking; no discrepancy was found between the visual
views and the imported footprint frame.

The known convention: back-side footprint child coordinates are used without a
second mirror; rotation is
`x' = x cos a + y sin a`, `y' = -x sin a + y cos a`.

## 4. Analysis and power validation (first slice)

The automated analysis checks are:

### Thermal

- A conduction-only bar matches an analytic linear temperature profile.
- A uniformly generated board balances convective loss against applied power.
- The real KiCad fixture solves, conserves heat and produces finite
  temperatures.
- A board with missing thickness is blocked with an explicit readiness reason.
- The app hides the thermal result when the workspace is in signal-integrity
  mode or the overlay is disabled.

### Signal integrity

- The microstrip calculator matches the published worked example in
  [NovaSolver's SI PCB design article](https://novasolver.jp/zh/electromagnetic/signal-integrity/si-pcb-design.html):
  FR-4, εr = 4.3, h = 0.2 mm, W = 0.392 mm → 50.0 Ω, εeff = 3.27. The
  implementation uses the standard zero-thickness Hammerstad–Jensen design
  approximations.
- A matched source/load line has no reflections and delays the half-step.
- A matched source with an open load doubles the incident step at the load.
- A mismatched line converges to the DC resistive divider.
- A rise time more than 200× the line delay is rejected as electrically short
  instead of being reported as a transmission-line result.
- Fixture extraction finds the outer copper layer, nearest reference layer,
  dielectric thickness/permittivity, routed length and dominant width.
- A missing reference plane is blocked; partial coverage is reported and is
  blocked below 50 %.
- Layer-length accounting and app-level selected-net/signal-analysis wiring
  are tested.

### Component intelligence and component losses

- A deterministic CSV BOM, an XLSX BOM workbook and a synthetic schematic/BOM
  fixture exercise header/sheet detection, reference ranges and multi-source
  merging.
- Netlist parser tests exercise components, fields, units/pins, nets, pin
  functions, provenance and rejection of non-netlist documents; root-schematic
  resolution tests cover board/project stems and hierarchical sheet references.
- Component inventory tests cover field provenance and conflicts, classification
  confidence, missing data, duplicate board references, pin/net attachment and
  topology-hint fallback with an explicit confirmation requirement.
- Connectivity recognition tests build four-switch buck-boost, synchronous buck
  and synchronous boost graphs and assert switch-node pairing, rail roles and
  rejection of unconnected/ambiguous graphs.
- Operating-point tests verify ideal-CCM buck/boost currents, duty derivation,
  manual-duty and output-power paths, equal-share parallel inductors, rejected
  transition/missing-condition cases and preservation of manual/LTspice/
  non-zero current overrides when filling empty fields.
- Operating-profile tests reject negative/non-finite inputs, zero switching
  frequency and out-of-range duty cycles, and verify that presets invent no
  electrical conditions.
- MOSFET, diode, inductor, capacitor and resistor loss models are checked for
  analytic breakdowns, optional switching/recovery terms, partial-result
  warnings and negative-input rejection.
- LTspice CSV/TSV/semicolon fixtures exercise time-column detection, numeric
  and monotonic-time validation, signal metrics, trapezoidal signed average
  V×I, negative-power preservation and the public synthetic demo fixture.
- App tests cover Power Analysis state creation, V×I assignment, loss-table
  replacement/ambient update, unmapped-component reporting, power-startup
  condition application/part selection and the Document-level
  switch-to-Thermal solve.

### External KiTherm 3D thermal

- Adapter unit tests aggregate duplicate component references, map the
  top/bottom convection boundaries with the requested ambient/convection and
  reject invalid/empty power requests.
- The opt-in test runs the real KiTherm CLI on a private board copy when
  `CIRCUITSCOPE_KITHERM_TEST_BOARD` is set, and checks positive power input,
  a finite Tmax/Tmin result and one returned source.
- The adapter records KiTherm/Gmsh/solver/backend/mesh provenance and keeps
  the result distinct from the board-plane solver.

### DC current distribution

- Analytic straight-trace tests use a synthetic net on the fixture outline with
  pad/track geometry aligned to the finite-volume grid. They check
  `R = L/(σwt)`, `V = IR`, `P = I²R`, `J = I/(wt)`, terminal voltage and
  current density at terminal/interior cells to relative 1e-6.
- A two-layer via test checks the plated-barrel resistance from
  `(drill/2 + plating)² − (drill/2)²`, the stackup copper-layer-center
  distance, vertical loss, barrel current density and layer continuity.
- Rejection tests cover unbalanced currents and terminals on disconnected
  copper. Terminal-pad listing, balanced two-terminal request construction,
  the background solve and CLI current flags are covered.
- Energy balance (`terminal power − edge/barrel loss`) is checked on the
  analytic and real-board cases; excluded isolated copper is counted and
  reported rather than silently energized.

### FastHenry loop and RLC ringing

- FastHenry adapter tests construct a U-loop deck (`.units mm`, S/m→S/mm
  conductivity conversion, three E segments, N1/N4 port and one frequency),
  parse `Zc.mat` complex port impedance and reject invalid dimensions.
- The opt-in FastHenry test (`CIRCUITSCOPE_FASTHENRY_TEST=1`) ran FastHenry
  3.0.1 on a 10×5 mm U-loop with 0.2×0.035 mm copper at 1 MHz and 2×1
  filaments: R = 0.061577 Ω, L = 20.753 nH, 40 filaments. The 25 mm loop
  conductor's analytic DC resistance is 0.061576 Ω, matching the extracted R.
- RLC analytic tests check underdamped (100 nH/1 Ω/1 nF: ζ = 0.05, natural
  15.915 MHz, 85.4468 % overshoot, 1.85447 V peak), critically damped (20 Ω)
  and overdamped (100 Ω) cases, including zero overshoot and settling time.
- The Switching & EM panel was rendered with the FastHenry U-loop and RLC
  controls. Its engine buttons were not pointer-automated; the FastHenry/RLC
  computations were exercised through the engine and state tests.

### Revision Lab and reports

- Revision unit tests cover deterministic fingerprints, identical revisions,
  changed/moved/removed components and added nets.
- Revision Lab tests import the fixture as a baseline synchronously and in a
  background thread; the background path is also exercised through the panel
  state.
- Report tests cover not-run labels, component inventory output, a solved
  thermal and DC-current section, and explicit Markdown write/readback.
- An end-to-end CLI run loaded SGP40-D-R4, compared it with the fixture
  baseline, and wrote a Markdown report. The diff reported 13 component
  additions, 0 removals and 2 changed components; 4 added nets, 1 removed and
  1 changed; 5 stackup and 8 count changes. The generated report included the
  board summary, inventory table, baseline diff, and labelled "not run"
  sections for analyses not executed.

### Datasheet reader

- The adapter probes `pdftotext` 26.01.0, rejects missing files, extracts
  selectable text from the fixture PDF, and truncates at a Unicode character
  boundary with a warning.
- The app-level background and blocking extraction tests load the fixture PDF
  and verify the extracted text; the report test confirms a loaded reference
  section. Tests skip cleanly when `pdftotext` is unavailable.
- Real SGP40-D-R4 datasheet: U1's local PDF yielded 53,458 selectable
  characters in 0.04 s; the report recorded the path, tool/version, counts and
  reference-only scope. The PDF text is not consumed by any solver.

### Optional AI assistant

- The command adapter test uses `cat` as a local provider: the prompt is passed
  on stdin and its stdout returns as the response. Empty-command, nonzero-exit
  and timeout cases are tested; no shell is used.
- The app-state test feeds a short report through `cat` and verifies that the
  report/request framing arrives, the output is held in advisory state, and no
  analysis input changes. The Revision Lab screenshot shows the off-by-default
  provider field and the advisory/no-network note.
- `ollama` is installed but no local model/server was available. No actual
  model response was validated, and CircuitScope makes no network request for
  AI assistance itself.

### Stripline extension

- The centered-stripline approximation was checked against the common
  IPC/NI expression for W = 0.2 mm, h_above = h_below = 0.2 mm,
  T = 0.0175 mm, b = 0.4175 mm and εr = 4.3: `Z0 = 43.325 Ω`,
  `εeff = 4.3`.
- A new 4-layer fixture routes `STRIP` on In1.Cu between full F.Cu and In2.Cu
  reference planes. Real import + extraction returns `Stripline`, both
  reference layers, 100% coverage, the expected Z0 and the thickness-weighted
  permittivity. Asymmetric spacing is unit-tested and warned about.
- The step response remains ideal/lossless; conductor/dielectric loss,
  coupling and field-solver validation are not included.

### Coupled microstrip modal extension

- The Hammerstad–Jensen symmetric coupled-microstrip formulas were checked
  against the published alumina example (`u = 1`, `g = 0.5`, εr = 10):
  Z0e = 59.15 Ω, Z0o = 37.09 Ω, εeff,e = 7.284, εeff,o = 5.820.
- A new 2-layer fixture (VCC victim / AGGR aggressor, 0.4 mm traces, 0.2 mm
  parallel edge spacing, 1.51 mm / εr 4.5) imports and extracts the nearest
  parallel pair. It reports Z0e = 169.93 Ω, Z0o = 55.61 Ω, k = 0.5069 and
  about 10 mm of near-parallel overlap. Same-net, out-of-range and stripline-
  pair rejection are tested; the report includes the modal result.
- This is a modal coefficient, not a NEXT/FEXT voltage. Stripline coupling,
  multi-aggressor analysis, dispersion and field-solver validation are not
  included.

### First-order signal loss

- At 1 GHz with σ = 58 MS/m and tanδ = 0.02, the computed skin depth is
  2.0898 µm and surface resistance 0.008250 Ω/sq.
- For the microstrip geometry W = 0.392 mm / h = 0.2 mm / εr = 4.3 the
  conductor and dielectric attenuation are 0.002733 / 0.002976 dB/mm; for the
  stripline geometry W = 0.2 mm / b = 0.4175 mm / εr = 4.3 they are
  0.006203 / 0.003775 dB/mm. Zero loss tangent and missing copper thickness
  are tested, as is invalid-frequency rejection.
- These are checks of explicitly approximate surface-current/standard
  dielectric expressions, not a lossy transient, eye, roughness,
  finite-thickness or field-solver validation.

### Tool discovery and 3D usability (2026-12-26)

- The shared resolver rejects missing tool names and resolves an absolute
  executable path. A GUI-like `PATH=/usr/bin:/bin` launch of the installed
  Switching & EM workspace auto-probed FastHenry and found
  `/home/naveenkumar/.local/bin/fasthenry` (3.0.1), enabling the run button.
  The opt-in FastHenry loop test still returned R = 0.061577 Ω / L = 20.753 nH.
- The KiTherm adapter was re-run through the same resolver: U1 source/body
  Tmax 117.80 °C with SPARTA 0.3.9 GPU; this is a fresh run of the same model,
  not a comparison measurement.
- `chill_vandu` 2D and 3D top/B.Cu-bottom captures were compared before/after.
  Brightness passes raised exposure, ambient/headlight/underside lighting,
  background and B.Cu pour color; 3D track ribbons use vertex join/cap disks
  and larger display-cell Z separation, and 2D tracks use matching per-vertex
  round joins/caps (including selection). The extra 2D highlight glow was
  removed. The unspecified mask substrate is now neutral charcoal, so the
  copper-pour clearance around traces no longer appears as a green halo.
- Free CAD-style trackball navigation was exercised on the debug build with
  X11 pointer automation: middle/right-drag orbit and Shift-middle pan changed
  the rendered view, and a horizontal drag from the bottom preset tilted and
  rolled the board away from the pole. Orbit drag drives the camera directly at
  0.010 rad/px; a unit test covers bottom-view tilt. The debug build's
  screenshots show the updated free-orbit help line.
- The project title block's top edge was measured at 18 px after the top-bar
  spacing change (previously close to the window edge).

### Real-board results at this snapshot

**Thermal, SGP40-D-R4:** `U1 = 0.5 W`, ambient 25 °C, 10 W/m²K per exposed
surface, 0.5 mm grid. The solver reported 2346 active cells, board-plane
temperature 67.28–78.29 °C, average 69.62 °C, 0.5 W applied and 0.5 W
convective loss, 312 iterations and relative residual 9.91e-10. These are
board-plane values only; no junction, package or case temperature is implied.

**Signal integrity, SGP40-D-R4 /VCC on F.Cu:** 55.68 mm extracted length,
0.500 mm dominant width, 1.510 mm dielectric with εr 4.50; `Z0 = 109.2 Ω`,
εeff = 3.068, one-way delay 0.325 ns. The nearest reference plane (B.Cu)
covers 84.1 % of the route, so the UI displays a partial-reference warning and
labels the result a first-order estimate. With 3.3 V drive, 50 Ω source,
1 MΩ load and 0.5 ns rise time, the ideal lossless step response gives
Γsource = −0.372, Γload = 1.000, 4.53 V peak and 3.30 V steady state. Inner-
layer stripline is validated separately; coupling, dielectric/conductor loss
and eye/crosstalk analysis remain absent.

**Power project understanding, 4-switch buck-boost:** the four populated
schematic files produced 168 schematic components. With the provided XLSX BOM
placed alongside the project for the test (the BOM lives outside the board
folder in the reference tree), the inventory reported 208 components, 184 BOM
matches, 142 MPNs, 142 manufacturers and 42 datasheets. `kicad-cli` 10.0.9
exported 90 nets / 427 pin connections. The connectivity recognizer identified
Q1/Q2 as the input leg at `/HS-1`, Q4/Q3 as the output leg at `/HS-2`, L1/L2
as bridging inductors, `VIN+` as input and `VOUT+` as output: a high-confidence
four-switch buck-boost. For 24 V → 12 V at 5 A the ideal-CCM estimate gives
duty 0.5, input current 2.5 A and 5 A total inductor current; the 2.5 A
equal-share value per parallel inductor is labelled as an assumption. The
board file is an empty placeholder, so no thermal result is reported.

**Power UI chain, SGP40-D-R4:** loaded `fixtures/ltspice_demo.csv` (synthetic,
13 samples, 0–2.4 µs, `Vds_Q1`/`Id_Q1`), assigned the 0.215 W signed average
V×I to C1, applied the active profile and observed the workspace switch to
Thermal and solve: one 0.215 W source, 2346 cells, 42.77–49.51 °C board-plane
temperature, average 44.19 °C. The waveform was loaded through the
`--waveform` CLI option; the UI's Use-V×I and Apply buttons were clicked in the
running app. This validates the wiring, not device accuracy or a realistic
capacitor application.

**KiTherm 3D, SGP40-D-R4:** the optional adapter ran KiTherm v0.3.0 with
Gmsh 4.15.2 and SPARTA 0.3.9 (GPU) on a private board copy, with U1 = 0.5 W,
ambient 25 °C and top/bottom convection 10 W/m²K. The run used 25,693 nodes /
108,822 tetrahedra and returned U1 source/body Tmax 117.76 °C in 9.22 s with
0.5 W in and out. The independent first-party board-plane solver returns
67.28–78.29 °C (average 69.62 °C). These are different models/domains, not
competing values for one defined junction temperature.

**DC current distribution, SGP40-D-R4 (0.25 mm grid, 0.1 A):**

- `/VCC`, J2 pad 2 → C1 pad 1: 778 active copper nodes, 10.097 mΩ, 1.010 mV,
  101 µW copper loss, 13.20 A/mm² peak in-plane density on F.Cu, zero modeled
  barrel current, 345 CG iterations (relative residual 9.77e-10).
- `GND`, J2 pad 1 → C1 pad 2: 13,471 active nodes, 4.374 mΩ, 437 µV, 44 µW
  total loss with 14 µW in vertical barrels, 4.94 A/mm² peak in-plane density
  and 3.86 A/mm² peak barrel/via density, 1165 iterations (relative residual
  9.58e-10).
- Both runs satisfy terminal-power/copper-loss balance to better than 1e-9 W.
  These are internal-consistency and analytic-model checks, not validation
  against an independent field solver or measurement.

## 5. Visual/interactive QA

The real application was launched and viewport screenshots were captured via
`--screenshot` (rendered by the actual app/wgpu pipeline, after 40 frames).

Checked states:

- Welcome screen.
- SGP40: 2D top; 2D bottom; 2D selected component; 2D GND net highlight.
- SGP40: 3D assembled; 3D selected component (U1); 3D GND highlight; 3D Layer
  stack.
- sneaky_assistant: 2D (4-layer board, top view) and 3D exploded 4-layer stack.
- Empty 4-switch board: 2D and 3D empty states.
- Nonexistent file path: import error page and error status.
- SGP40 Analyze workspace: 2D and 3D thermal heatmaps for `U1 = 0.5 W`;
  signal-integrity extraction for `/VCC` with a partial-reference warning; the
  step-response panel before and during playback.
- 4-layer stripline fixture in Signal Integrity: STRIPLINE badge, In1.Cu
  selection, Z0 43.3 Ω, effective εr 4.300, delay 0.0069 ns/mm and 100%
  reference coverage.
- 2-layer coupled-pair fixture in Signal Integrity: VCC victim and AGGR
  aggressor (selected via `--coupling-aggressor`), coupling section,
  0.200 mm nearest parallel edge spacing and the modal read-outs.
- The SI line-loss inputs/readouts sit below the initial 900px viewport in the
  captured signal workspace; the formula tests and report loss section
  validate that path.
- `chill_vandu` 2D and 3D top/B.Cu-bottom before/after captures showing
  brighter copper/background, joined track corners in both views, neutral
  default-mask clearances, a bright blue B.Cu underside and the free-trackball
  orbit help line; the project title's increased top spacing; and Switching &
  EM showing FastHenry READY from a minimal-PATH launch (the Run button was not
  pointer-clicked in that capture).
- 4-switch schematic inventory, netlist-backed topology evidence and power
  condition loading; SGP40 Power Analysis component/provenance detail, loss
  editor, waveform signal mapping, post-V×I loss table and the resulting
  thermal heatmap.
- Thermal panel with the first-party board-plane result and the KiTherm 3D
  engine section (not yet engine-checked in the screenshot state).
- Power Integrity workspace on SGP40 `GND`: 0.1 A, 0.25 mm grid, J2 pad 1 as
  source and C1 pad 2 as sink, solved through the CLI startup path; the 2D
  F.Cu current-density overlay, legend, terminal/layer tables and warnings are
  visible.
- six-workspace Analyze navigation and the Switching & EM workspace with
  FastHenry U-loop fields, RLC fields and the truthful coupling/openEMS note;
  engine buttons were not pointer-automated in the screenshot state.
- Revision Lab with the current summary and a loaded fixture baseline showing
  component/net/stackup/count diffs; the report export button was rendered but
  the file dialog was not pointer-automated. The same report path was exercised
  through the CLI `--baseline`/`--report` startup route.
- Power workspace with U1 selected and the real SGP40 PDF loaded through
  `--datasheet`; the Datasheet reader sits below the initial 900px viewport.
  Extraction, background/blocking state, search limits and report metadata are
  covered by state tests and the generated report rather than a visible
  screenshot of the reader text.
- Revision Lab optional AI assistant section: off by default, empty provider
  command field, advisory/no-network note; the command/review were not run in
  the screenshot because no local model was available.

State/CLI checks (these use the same document operations as the UI controls):

- Top/Bottom 2D views mirror the board and switch active copper/silk.
- Visibility lists and side switches update view state.
- Fit and camera presets produce stable views.
- Net highlight dims other copper in both 2D and 3D.
- Component select opens the provenance-aware inspector and selection outline.
- CLI launch presets/selection automate the same document state.
- CLI `--panel analysis`, `--solve-thermal`, `--analysis signal` and
  `--analyze-signal` open the same document operations as the UI controls.

### Direct interaction QA

The release binary was also run under X11/XWayland and driven with `xdotool`
using the real UI hit boxes. Verified:

- switching 3D → 2D → 3D from the top bar;
- selecting the Parts tab and typing `u1` into the focused search field, which
  filtered the list to “1 of 15 components”;
- clicking the exposed U1 thermal pad in the 2D canvas selected Pad 7 and
  opened the pad inspector (pads intentionally take hit-test priority over
  footprints);
- enabling Measure and clicking two board points drew a line labelled
  `6.215 mm` with `Δ 6.22 mm` in the status bar;
- orbiting the 3D camera by dragging inside the viewport;
- switching to 3D after the text field had focus.

The new analysis UI was additionally driven with the debug build under
X11/XWayland:

- scrolling the long signal-integrity panel reached the waveform;
- clicking Play changed the control to Pause and advanced the displayed time
  (observed at 1.181 ns) while the waveform playhead, instantaneous line strip
  and source/load read-outs updated.
- in Power Analysis, scrolled the long panel, loaded the synthetic waveform via
  `--waveform`, verified the auto-selected voltage/current signals and signed
  average, clicked **Use V×I for selected component**, observed C1's loss-entry
  source change to LTspice waveform, clicked **Apply losses & solve thermal**,
  and observed the mode change to Thermal with the 0.215 W source, 2346 cells
  and 42.77–49.51 °C heatmap.

The app remained responsive during playback. Pointer clicks on the Thermal and
SI mode toggles were also verified in both directions: switching to Thermal
showed the computed heatmap, and switching back to SI hid it and restored the
previously computed signal result.

The final installed release (version 0.1.0) was smoke-tested as well:
`--screenshot` runs for Power Analysis with the synthetic waveform and for
Signal Integrity both exited 0 on SGP40-D-R4, a connectivity/topology Power
Analysis run with `--vin 24 --vout 12 --iout 5 --fsw 100000
--power-component Q1` exited 0 on the four-switch project, and
`gtk-launch navelect-circuitscope` with a minimal `PATH` started the installed
binary. The tracked welcome image was regenerated from an installed release.

These tests used an X11/XWayland window; the native Wayland path was used by the
regular screenshot runs but not pointer-automated. Not yet scripted:

- the native file dialog (including the Power Analysis waveform import button;
  waveform loading was automated through `--waveform`);
- the new operating-point “Fill empty loss-model currents” button and
  connectivity/operating-point panel controls; their engine/state behavior is
  tested, but the final pointer-automation pass could not reliably deliver
  synthetic clicks in the current X11 session, so this specific UI path still
  needs a manual desktop pass;
- the KiTherm Check engine and Run KiTherm 3D buttons; the adapter was run
  directly through its opt-in test, while the button/background polling path
  was not pointer-automated in this session;
- the Power Integrity net/pad combos, Solve button, overlay-layer combo and
  overlay checkbox; the screenshot path exercised the CLI startup/solve route
  and the 2D rendering, while the full in-UI control flow was not
  pointer-automated;
- the Switching & EM Check/Run/Use-R/L/Calculate buttons and mesh controls; the
  panel was rendered, while the engine operations were exercised through unit
  and opt-in external tests rather than pointer automation;
- the six-workspace navigation buttons, Revision Lab baseline file dialog,
  report export file dialog and baseline-clear button; the CLI
  `--baseline`/`--report` route and unit tests exercised the underlying
  operations and rendering, not pointer clicks;
- the Datasheet reader file dialog and search field; extraction was exercised
  by the fixture/state tests and the real-PDF CLI report path, not pointer
  typing or scrolling to the reader section;
- the AI provider command field, review request, Run AI review and Clear
  buttons; command plumbing was exercised by state/engine tests rather than
  pointer clicks, and no model was available;
- the SI aggressor/victim combo and Analyze coupling button; the startup
  `--coupling-aggressor` path and engine/state tests exercised the underlying
  extraction, not pointer selection;
- the SI frequency/conductivity/loss-tangent inputs; the loss formula tests,
  report rendering and startup report path exercised the same values, not
  pointer typing;
- drag-and-drop of a project file;
- scroll-wheel zoom, Shift+left/right-drag pan and 3D click-selection through
  the UI (middle/right orbit, Shift+middle pan and bottom-view horizontal tilt
  were pointer-verified; the camera/picking maths has unit tests);
- global keyboard shortcuts (Ctrl+O, 1/2, F, M, Esc) and 3D toolbar buttons
  (Layer stack, Iso/Top/Bottom, Fit).

Those remaining gestures need a manual desktop QA pass before release.

### Screenshot environment note

The session had no usable hardware Vulkan device; wgpu reported
`llvmpipe (LLVM 22.1.8, 256 bits)` and many DRM/Vulkan loader warnings unrelated
to app logic. Screenshots therefore verify visual correctness, not real-GPU
performance. The offscreen depth/MSAA/background/composite pipelines were
exercised under llvmpipe.

Screenshots are kept under the git-ignored `screenshots/` directory because
some show external user projects. Do not publish those without permission.

## 6. Importer robustness observations

- KiCad 10 nets are name-only in the board file; pads/pads' nets resolve through
  names and legacy numeric tables where present.
- Some boards include `fp_poly`, line and arc graphical shapes; these display on
  their layers but do not create electrical connectivity.
- Extracted board geometry includes mounting holes and cutouts; the 3D slab
  renders them as holes.
- Zones/fills were verified visually (copper pours present, split by
  clearances) and structurally counted; zone-only pad connections lower the
  connectivity metric.
- The 3D package envelopes are intentionally not validated as mechanical data.

## 7. Not yet validated

- Exact KiCad version coverage beyond the fixtures used (KiCad 6/8/9 need more
  real-board fixtures).
- File dialog interaction (the native picker is environment-dependent; CLI
  launch was verified).
- Interaction at very large board sizes (hundreds of footprints) and on real
  GPU hardware.
- STEP/VRML model dimensions/geometry (not implemented).
- The first-order board-plane thermal and microstrip/SI results against
  measurements or independent field solvers; likewise, the first-order
  component loss models and LTspice V×I averaging are not validated against
  hardware measurements. Their analytical checks pass, but they are not fit
  for sign-off.
- Stripline accuracy against an independent field solver, coplanar/lossy/
  dispersive signal integrity, NEXT/FEXT crosstalk, stripline and
  multi-aggressor coupling, eye diagrams and multi-port S-parameters.
- Surface-roughness, finite-thickness/edge-current and dispersion corrections
  to the line-loss estimate, and any lossy-transient or eye validation.
- Full 3D/transient thermal, junction/package/case temperatures, current
  density, parasitic extraction and electromagnetic analysis.
- KiTherm Elmer-solver selection, radiation/airflow/buoyancy/transient
  options, adaptive meshing/sweeps, cancellation of an in-flight external
  process and retained run workspaces; only the fixed-convection steady-state
  default path was exercised. KiTherm source/body temperatures are not a
  datasheet-grounded junction-temperature validation.
- DC current distribution against an independent field solver or hardware
  measurement, AC/skin-effect/transient current, three-dimensional current-
  density rendering, multi-terminal UI operation, drill-hole removal from
  in-plane copper, component-pin/solder resistance and netless copper graphics.
- FastHenry extraction from actual board copper/components/ports (only a
  user-entered U-loop is tested), aggressor/victim coupling, FasterCap
  capacitance extraction, openEMS full-wave EM, and RLC predictions against
  hardware or a switching-device simulation.
- Segment-level geometry or electrical revision diffs, cross-app baseline
  persistence, HTML/PDF/CSV/JSON report formats, report templates/reopening,
  and reports as sign-off documents.
- OCR of scanned datasheet PDFs, online/provider datasheet retrieval,
  persistent datasheet caches, automatic rating/parameter extraction and
  datasheet-grounded operating-point or thermal models.
- Actual AI model responses, model/provider quality, provider-specific API
  authentication, prompt-injection resistance and long-running provider
  cancellation; only command plumbing, timeout and error behavior were
  validated.
- Diode-rectified/topology variants beyond the supported four-switch and
  synchronous buck/boost recognition (diode-rectified, transformer-isolated,
  parallel-device, multi-stage/ambiguous networks).
- Ideal-CCM operating-point currents against SPICE/hardware measurements and
  ripple/transition-mode behavior; the current equations are analytic
  first-order checks, not device-accurate validation.
- Netlist extraction on projects with complex hierarchy/bus variants beyond
  the tested SGP40 and four-switch schematics; `kicad-cli` versions and
  annotation-warning behavior may vary.
- Datasheet content retrieval, provider/LCSC lookup, persistent component
  database/cache and SPICE model association.
- XLS/XLSM/ODS workbook paths (implemented through `calamine`) and multi-sheet
  BOM selection; only a synthetic XLSX and the real XLSX BOM were exercised.
- Power Analysis editing through the full UI: profile-field edits, loss-model
  model/value edits, mode/profile switching, component selector filtering and
  the native waveform file dialog were not all pointer-automated.
- LTspice binary `.raw` import (not implemented).
- Windows/macOS behaviour and installers.

## 8. Future analysis and solver validation gates

No analysis or solver feature may be called “supported”, sign-off-ready or
validated until at least:

1. Analytical/reference cases pass within documented tolerances.
2. Inputs and assumptions are explicit and traceable.
3. Model/solver identity/version (where applicable) and configuration are
   recorded.
4. Results are compared to measurements or independent references where
   available.
5. Limitations and unmodelled physics are shown in the UI and reports.

See [SIMULATION_ENGINES.md](../SIMULATION_ENGINES.md) for candidate-specific
validation plans.
