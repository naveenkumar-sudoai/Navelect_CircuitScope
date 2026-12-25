# Contributing to Navelect CircuitScope

## Getting set up

1. Install Rust stable 1.95 or newer (edition 2024).
2. Install Fedora build/runtime packages (see [DEPENDENCIES.md](DEPENDENCIES.md)).
3. Confirm the workspace builds:

```bash
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all -- --check
```

4. Launch against a KiCad project:

```bash
cargo run --release -- /path/to/project.kicad_pro
cargo run --release -- /path/to/board.kicad_pcb --view 3d --scene stack
```

Read [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md), [ARCHITECTURE.md](ARCHITECTURE.md)
and the relevant ADRs in [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) before
changing architecture or adding a dependency.

## Ground rules

- Never fabricate engineering values, solver results, temperatures, currents,
  field data, parasitic values or accuracy claims.
- No AI or network dependency for core import/viewing/validation. AI may only be
  an optional future explanation layer over real data.
- Keep `cs-core` UI-independent. Keep solver-specific I/O outside `cs-core` and
  out of the `Document` model.
- Preserve provenance categories (file value, computed geometry, visual
  estimate, solver input/output, measured, user assumption, component source
  (board/schematic/BOM), loss source (manual/model/LTspice)).
- Import the actual geometry. Do not draw invented traces/copper.
- Unknown or approximated constructs must produce a visible finding/diagnostic.
- Do not copy code from KiCad, GPL/AGPL solvers or other incompatible projects.
- Do not commit user boards, datasheets, proprietary screenshots or fetched
  third-party assets without the right to redistribute them.
- Component classes/topology hints are not schematic connectivity. Keep their
  evidence/confidence and confirmation requirement visible; never derive
  currents or losses from a topology hint automatically.
- Missing optional loss inputs must remain missing/partial, not silently zero;
  never substitute a component rating for an operating current.

## Repository conventions

```text
crates/cs-core    domain model, geometry, validation (no UI)
crates/cs-kicad   parser, board/schematic/BOM importer, project resolution
crates/cs-analysis thermal, signal, component-intelligence and loss engines (no UI)
crates/cs-app     application, renderers, UI; binary `circuitscope`
fixtures/         deterministic synthetic boards, BOM workbooks and waveform files
docs/             research, validation, images
packaging/        desktop entry
scripts/          developer/install helpers
```

- Model units remain millimetres. Board coordinates are Y-down. Convert to the
  3D frame only in 3D rendering/picking.
- Use `LayerView`/`Document` state for visibility; do not bake user visibility
  into the importer.
- Keep CLI automation options thin wrappers around the same operations as the
  UI.
- Add a clear public API/type rather than reaching across crate boundaries.

## Changing the importer

1. Add/extend a fixture under `fixtures/` that reproduces the construct.
2. Implement parsing in `cs-kicad`, map it to a `cs-core` type, and preserve
   values with units.
3. Update validation findings for approximations/unsupported cases.
4. Add unit tests for the S-expression behavior and an integration test for the
   imported board.
5. Check 2D and 3D visuals if the geometry is rendered.
6. Run the opt-in external-board regression check:

```bash
CIRCUITSCOPE_REFERENCE_PCB=/path/to/board.kicad_pcb \
  cargo test -p circuitscope-kicad --test import_boards \
  imports_optional_real_board -- --nocapture
```

Do not make the test suite depend on files outside this repository by default.
External boards are opt-in.

## Changing rendering/UI

- The 3D viewport must remain depth-tested with its own offscreen target/MSAA.
- Keep 2D and 3D selection semantics aligned; an item selected in one view is
  the same logical `ItemRef` in the other.
- Add visual QA screenshots for new states. Use synthetic fixtures or rights-
  cleared boards for public documentation. `screenshots/` is git-ignored.
- Check both top and bottom 2D views and 4-layer boards when changing copper
  ordering/visibility.
- Labels, warnings and inspector text must not overstate approximations.
- Follow the existing dark theme and restrained accent usage.

Useful QA command:

```bash
cargo run --release -- board.kicad_pcb --view 3d --scene stack \
  --screenshot artifacts/stack.png --width 1440 --height 900
```

## Component-intelligence and loss-workflow changes

- Import only real schematic/BOM fields and preserve each field's source and
  detail. Conflicts must remain visible; do not silently overwrite a board/
  schematic value with a BOM value.
- Any new component class needs its evidence/confidence and deterministic
  tests. Connectivity-backed topology rules must be derived from the netlist
  graph and tested against supported/rejected graph shapes; component-mix
  fallbacks must stay visibly separate.
- Schematic connectivity currently comes from optional `kicad-cli` netlist
  export. Keep its absence/failure visible; do not silently replace missing
  netlist data with component-mix guesses. Topology recognition/operating-point
  tests must cover supported and rejected topologies and preserve manual/LTspice
  loss entries.
- Any new loss model needs its formula, required inputs, analytic tests,
  negative-input handling, completeness/partial-result flags and a visible
  source label. Unmodelled terms must be reported, not silently assumed zero.
- Current-distribution changes need resistor-network/barrel analytic checks or
  an independent reference, explicit source/sink boundary conditions and clear
  exclusions; never approximate a board with one lumped resistor or infer
  operating current from a net name.
- Revision/report changes must keep "not run" sections explicit, state the
  summary-level fingerprint/diff scope, and never imply persistence or
  sign-off. Report renderers need tests for both missing and solved analyses.
- Datasheet extraction remains reference-only. Do not feed extracted text into
  a solver without an explicit, provenance-tracked user-confirmation flow;
  preserve missing-tool, OCR, truncation and search-limit behavior in tests.
- AI assistance must stay optional, off by default and advisory. Never let
  model output set analysis inputs, solver outputs or report content, never
  bundle a provider/model/credential, and test timeout, failure and bounded
  output behavior.
- SI extraction changes must retain layer-kind, reference-coverage and
  asymmetry warnings, and add formula or fixture coverage; do not present the
  centered-stripline approximation as a field-solver or lossy-line result.
- Coupled-microstrip changes must retain the published-example/fixture checks
  and must not label the modal coupling coefficient as a NEXT/FEXT voltage or
  imply stripline/multi-aggressor support.
- Line-loss changes must keep user material assumptions, skin-depth/
  thickness warnings and the formula limits visible; do not present the
  estimate as a lossy-transient, eye, roughness or field-solver result.
- Add small synthetic BOM/workbook/waveform fixtures for parser behavior.
  Provider/datasheet network work must be optional and provenance-preserving.
- Keep the Power Analysis UI limitations text in sync with the implemented
  slice.

## Solver/engine and analysis contributions

A solver adapter or a first-party analysis model is incomplete unless:

- it provides explicit typed readiness, inputs, result and error types; an
  external adapter uses the planned normalized engine contract once that exists,
- it records model/solver identity/version and environment where applicable,
- it records every input, material, boundary/operating condition and assumption,
- an external job supports progress/cancellation and logs,
- readiness reasons are specific (missing geometry/condition/model/solver),
- it includes analytical validation cases and documented tolerances,
- it makes no claim beyond the physics/model it solves,
- it blocks or clearly flags geometry outside the model's validity range,
- its license and redistribution status are reviewed before bundling.

GPL/AGPL tools must remain external optional dependencies unless a deliberate
product-license decision says otherwise. Do not link or vendor them by default.

External adapters must run on a private temporary copy of the user's project
(or explicitly write a declared output), capture tool/solver versions and
command stages, and never silently fall back to invented results. Opt-in
integration tests must print/record what they exercised and skip cleanly when
the external tool is absent.

The current KiTherm and FastHenry adapters are interim exceptions: they report
a running state and capture process/result logs, but an in-flight external
process cannot yet be cancelled and temporary meshes/decks are discarded
instead of being retained as run artifacts. The FastHenry adapter maps only a
user-entered U-loop, not board copper; label that gap wherever it is surfaced.

## Tests and quality

Required before proposing a change:

```bash
cargo fmt --all -- --check
cargo check --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets -- -D warnings
```

Also verify the application manually with a real KiCad board when the change
affects import, rendering or interaction. Capture/compare screenshots.

Test expectations:

- New behavior gets a deterministic test, or a documented reason why it cannot
  be tested automatically.
- Tests must not depend on the user’s workspace layout, network access or
  installed KiCad/solvers by default.
- External-tool integration tests are opt-in and print what they exercised.

## Documentation

When behavior changes, update the relevant files:

- [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md) — status, constraints, next steps
- [ARCHITECTURE.md](ARCHITECTURE.md) — modules/data flow/interfaces
- [ROADMAP.md](ROADMAP.md) — phase status/exit criteria
- [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md) — verified done/not done/known
  issues
- [TECH_STACK.md](TECH_STACK.md) / [DEPENDENCIES.md](DEPENDENCIES.md) — new
  crates, versions, licenses, system prerequisites
- [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) — significant architecture choices
- [SIMULATION_ENGINES.md](SIMULATION_ENGINES.md) — solver candidates and
  validation state

## Commit/PR expectations

- Keep commits focused; separate importer, renderer, UI and docs work where
  practical.
- Describe user-visible behavior and verification (tests and screenshots).
- State which analysis models were exercised, what inputs were used and whether
  any data is synthetic; do not imply full-physics or sign-off validation.
- Call out license/redistribution implications of new dependencies/assets.
- Update context docs in the same change as architecture/status changes.

## Open product questions

- Application license selection (currently `UNLICENSED`).
- STEP/VRML component-model strategy.
- How far first-party thermal/SI models should go before adding external
  full-physics solvers, and which solvers can be bundled versus only detected at
  runtime.
- Project file format and migration versioning.
