# Validation Log

**Snapshot:** 2026-12-24 · v0.1.0 analysis preview  
**Environment:** Fedora Linux 44, Rust 1.100.1, Mesa llvmpipe software Vulkan
(no hardware DRM device in the session).

This log records what was actually verified for import, geometry, rendering,
interaction and the first-order analysis slice. The thermal and
signal-integrity checks below validate those narrow models against analytical
cases and a few encoded examples; they are **not** sign-off, measurement
validation or full-physics solver validation.

## 1. Deterministic test suite

Command:

```bash
cargo test --workspace --locked
```

Result at the snapshot: **53 tests passed, 0 failed**.

Coverage by area:

- `cs-core`: geometry, arc reconstruction, rotation convention, polygon area,
  net summaries, shared pad geometry (6 tests).
- `cs-kicad` unit: S-expression comments, escapes/Unicode, nesting/error
  locations, outline stitching/open-chain handling (6 tests).
- `cs-kicad` integration: name-only KiCad 10 nets, legacy numeric nets, project
  folder discovery, malformed `.kicad_pro` non-blocking import, rejection of
  non-board files, optional real-board smoke/regression (6 tests).
- `cs-analysis`: thermal analytic/conservation/readiness cases (4 tests) and
  microstrip/reflection/extraction/reference-coverage cases (10 tests).
- `cs-app`: polygon-with-holes/islands, pad shapes/rotation, 2D hit-testing,
  2D bottom-view coordinate round-trip, 3D ray-AABB and projected picking,
  scene generation for board/stack, visibility switching, selection/net
  highlight, automation selection specs, drop entry selection, thermal
  overlay/mode gating, selected-net resolution and signal-analysis wiring
  (16 tests).
- binary/CLI: display, thermal and signal-integrity option parsing and
  invalid-value rejection (5 tests).

The optional real-board test returns early if `CIRCUITSCOPE_REFERENCE_PCB` is
unset. It is included in the 53 count.

Tooling at the snapshot (isolated Rust 1.100.1 toolchain):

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
without error and produced an empty-board UI/finding state. The schematic and
libraries were discovered, but no geometry was fabricated.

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

## 4. Analysis validation (first slice)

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
layer stripline, coupling, dielectric/conductor loss and eye/crosstalk
analysis are not part of this result.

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

The app remained responsive during playback. Pointer clicks on the Thermal and
SI mode toggles were also verified in both directions: switching to Thermal
showed the computed heatmap, and switching back to SI hid it and restored the
previously computed signal result.

These tests used an X11/XWayland window; the native Wayland path was used by the
regular screenshot runs but not pointer-automated. Not yet scripted:

- the native file dialog;
- drag-and-drop of a project file;
- scroll-wheel zoom, Shift/secondary/middle pan and 3D click-selection through
  the UI (the camera/picking maths has unit tests);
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
  measurements or independent field solvers; their analytical checks pass, but
  they are not fit for sign-off.
- Inner-layer stripline, coplanar/lossy/dispersive signal integrity, crosstalk,
  eye diagrams and multi-port S-parameters.
- Full 3D/transient thermal, junction/package/case temperatures, current
  density, parasitic extraction and electromagnetic analysis.
- Schematic/BOM parsing (not implemented).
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
