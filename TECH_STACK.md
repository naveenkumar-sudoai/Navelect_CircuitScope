# Technology Stack

> Decision date: 2026-12-24; dependency refresh 2026-12-25. Versions are the
> resolved workspace versions at that date. Re-run `cargo tree`/`cargo metadata`
> when updating.

## 1. Summary

| Layer | Choice | Why |
|---|---|---|
| Language | Rust, edition 2024, MSRV 1.95 | Native performance, safety, one codebase across desktop OSes |
| UI | `eframe`/`egui` 0.38.1 | Fast custom professional chrome, immediate-mode inspection panels, direct native input |
| 3D | `wgpu` 30.0.2 via custom egui callback | Native cross-platform GPU, full control of depth/MSAA and future field meshes |
| 2D | egui painter + own CPU geometry | Precise engineering overlays and click-testing without an embedded browser |
| 3D math | `glam` 0.34.4 | Fast, well-tested camera/projection maths |
| Triangulation | `earcutr` 0.5.0 | ISC-licensed polygon-with-holes triangulation |
| Parsing | Own KiCad S-expression reader | No KiCad install, no GUI dependency, explicit diagnostics and unknown-node tolerance |
| Schematic connectivity | Optional `kicad-cli sch export netlist` | Uses KiCad's authoritative hierarchy/bus/power-symbol netlister; absence is explicit |
| BOM parsing | `csv` 1.4 + `calamine` 0.41 | Mature CSV and spreadsheet readers; no spreadsheet application needed |
| File dialogs | `rfd` 0.15.4 | Native file/folder picker on Linux/macOS/Windows |
| Screenshots | `image` + egui viewport screenshot | QA verification without platform-specific screen capture |
| Analysis policy | First-party `cs-analysis` for first-order thermal/SI, DC current, topology and losses; `cs-engines` for optional KiTherm 3D; other external adapters later | Own models are testable and offline; restrictive external solvers stay isolated and optional |
| DC current distribution | First-party per-layer sheet-current finite-volume network, Jacobi-preconditioned CG, stackup/via barrels | Geometry-aware drop/loss current-density without an external field solver; explicitly DC |
| Higher-fidelity thermal | Optional external KiTherm 0.3.0 + Gmsh + SPARTA/SciPy | Real 3D source/package thermal via an installed GPL/AGPL stack; not bundled or required |
| Revision/report | First-party FNV-1a structural summary + Markdown renderer | Session revision comparison and report export with no new dependencies; explicitly summary-level |
| Datasheet text | Optional Poppler `pdftotext`; first-party background/search state | Extracts selectable local PDF text as reference only; no OCR/provider/cache and no solver input |
| Optional AI assistance | User-configured external command; no bundled provider/model/network client | Advisory report review only; output excluded from reports and never consumed by solvers |

## 2. Desktop framework evaluation

The project needs a professional interactive 2D/3D workbench, not a form-based
app. Requirements used for evaluation:

- native window and fast drawing,
- custom 2D overlays and a depth-tested 3D viewport,
- interactive selection/inspection panels,
- file drag/drop and native dialogs,
- Linux first, Windows/macOS later,
- permissive or clearly understood licensing,
- manageable binary size and build dependencies.

### egui + eframe + custom wgpu

- **License:** MIT OR Apache-2.0.
- **Strengths:** mature immediate-mode UI; native windowing; custom painter for
  engineering overlays; direct access to the wgpu device through eframe's render
  state; MIT/Apache licensing; a single Rust tree; simple iterating on dense
  panels.
- **Trade-offs:** immediate mode means rebuilding UI each frame;
  professional docking/workspace management must be implemented or borrowed;
  the 0.38 API is still evolving (App::ui, Panel, style changes).
- **Rendering:** we do not use egui's 2D renderer for the board's 3D. We render
  offscreen with wgpu and composite the texture into egui's pass. This gives
  proper depth/MSAA and an independent path for future solver meshes.
- **Decision:** selected.

### iced

- **License:** MIT.
- **Strengths:** elegant retained/Elm-style UI; wgpu backend; good defaults.
- **Trade-offs:** custom multi-layer painting and embedded 3D need more
  bespoke integration; fewer examples for scientific/CAD overlays; larger
  review surface for this team’s interaction model.
- **Decision:** not selected.

### Slint

- **License:** GPLv3 / commercial licensing options (confirm current terms for
  your distribution model).
- **Strengths:** declarative UI, good native rendering, embedded focus.
- **Trade-offs:** custom 3D viewport integration is less direct; GPL/commercial
  licensing adds complexity for a product whose full license is undecided.
- **Decision:** not selected.

### Bevy

- **License:** MIT OR Apache-2.0.
- **Strengths:** excellent high-performance ECS/game engine, wgpu renderer,
  large plugin ecosystem.
- **Trade-offs:** ECS and game-loop architecture are heavier than a CAD tool
  needs; UI is usually `bevy_egui` or another layer; build/compile cost and
  upgrade churn.
- **Decision:** not selected. Could be revisited for a dedicated field
  visualisation module.

### Tauri + web frontend

- **License:** MIT OR Apache-2.0.
- **Strengths:** mature web UI tooling, easy rich HTML/CSS design, three.js/WebGL
  for 3D, Rust backend.
- **Trade-offs:** depends on a webview runtime (WebKitGTK on Linux, WebView2 on
  Windows, WKWebView on macOS) and its GPU/compositing quirks; adds a JS
  toolchain and IPC boundary; browser rendering context varies by platform.
  The desired product is a native engineering workbench; we prefer a single
  controlled rendering path.
- **Decision:** not selected.

### VTK / ParaView

- **License:** VTK and ParaView are BSD-3-Clause.
- **Strengths:** professional scientific visualisation, volumes, contours,
  vector fields, exporters (VTU/VTM) and ParaView itself.
- **Trade-offs:** large C++ dependency and runtime, embedding into a native
  workbench is heavy, and a bespoke PCB UI still needs to be built around it.
  Useful for optional advanced result exports and validation comparison.
- **Decision:** not embedded in 0.1.0. Keep as a future export/interop option
  and a reference for scientific colour/volume presentation.

## 3. Why not use KiCad’s own APIs for import?

| Approach | Observation | Decision |
|---|---|---|
| KiCad Python SWIG (`pcbnew`) | Couples import to a specific KiCad Python environment and internal ABI; less ideal for a standalone app | Not used |
| KiCad IPC API | Stable, language-agnostic, but KiCad 9/10 only supports a **running GUI**; headless support is planned for KiCad 11. No plotting/export in 9/10 | Not used as core importer |
| `kicad-cli` | Its schematic exporter gives authoritative hierarchical netlists; not used as the board-geometry API and not guaranteed to be installed | Optional netlist-connectivity helper; absence is reported |
| Direct S-expression importer | Works offline without KiCad; reads actual source geometry; we control diagnostics and performance | Selected |

Sources:
[KiCad board file format](https://dev-docs.kicad.org/en/file-formats/sexpr-pcb/) and
[KiCad IPC API limitations](https://dev-docs.kicad.org/en/apis-and-binding/ipc-api/for-addon-developers/).

### Emerging Rust crates

New crates such as `kicad-tools-rust` / `ecad-model` / `pcb-scene3d` and
`kiutils-rs` appeared recently (late 2026) and may be valuable references. They
are young projects with small adoption, and tying the product’s data model to
them would add an API-stability and license-review dependency. We built the
importer/model around the official file format and can reconsider these crates
later if they mature. We do not copy or depend on their code today.

## 4. Relevant resolved versions

| Crate | Version | License |
|---|---:|---|
| `eframe` / `egui` | 0.38.1 | MIT OR Apache-2.0 |
| `egui-wgpu` | 0.38.1 | MIT OR Apache-2.0 |
| `wgpu` | 30.0.2 | MIT OR Apache-2.0 |
| `winit` (transitive) | 0.30.13 | Apache-2.0 |
| `glam` | 0.34.4 | MIT OR Apache-2.0 |
| `earcutr` | 0.5.0 | ISC |
| `rfd` | 0.15.4 | MIT |
| `ashpd` (transitive via rfd) | 0.11.1 | MIT |
| `serde` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 |
| `csv` | 1.4.0 | Unlicense OR MIT |
| `calamine` | 0.41.0 | MIT |
| `thiserror` | 2.0.24 (and 1.0.69 transitively) | MIT OR Apache-2.0 |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| `image` | 0.25.10 | MIT OR Apache-2.0 |
| `env_logger` / `log` | 0.11.13 / 0.4.35 | MIT OR Apache-2.0 |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 |

Optional external tools observed/validated in the current environment (not
linked or bundled): KiTherm v0.3.0 (GPL-3.0-or-later), Gmsh 4.15.2, SPARTA
0.3.9 (AGPL-3.0), SciPy, KiCad `kicad-cli` 10.0.9, FastHenry 3.0.1
(upstream license file absent; Nixpkgs labels it LGPL-2.0-only). Elmer,
FasterCap and openEMS were not installed. Poppler `pdftotext` 26.01.0 is used
for local datasheet text and is not bundled. `ollama` is installed but has no
local model/server; no actual AI model was validated.

Font assets:

- Inter — SIL Open Font License 1.1.
- JetBrains Mono — SIL Open Font License 1.1.
- The application icon is a generated Navelect asset.

The full direct dependency table and system requirements are in
[DEPENDENCIES.md](DEPENDENCIES.md).

## 5. Important framework-specific integration notes

These are easy-to-get-wrong details discovered in this build:

- **egui 0.38** uses `eframe::App::ui(&mut Ui, &mut Frame)`, not the older
  `update(&Context, &mut Frame)`. Top/side panels are `egui::Panel` builders
  attached to the root `Ui`; `SidePanel`/`TopBottomPanel` no longer exist.
- `egui::Context::wants_keyboard_input` is now
  `egui_wants_keyboard_input`; style access moved to
  `global_style`/`set_global_style` or theme-specific APIs.
- A custom egui-wgpu callback gets a render pass **without depth**. For 3D
  depth/MSAA, render to your own target in the callback's `prepare` stage and
  composite the resolved texture in `paint`.
- The render pass depth format must match every pipeline used with it. The
  background pipeline needs a no-write/always depth state if it shares a
  depth-attached pass.
- wgpu 30 uses `Option<bool>` for depth write/compare and
  `Option<&BindGroupLayout>` in pipeline layout bindings. Query versions and
  read the local source before applying online examples.
- **glam 0.34** moved camera helpers into
  `glam::camera::rh::{view,proj}`. For WebGPU NDC Z 0..1 / Y-up, use
  `rh::proj::directx::perspective` and `rh::view::look_at_mat4`.
- KiCad footprint child coordinates for back-side footprints are used without
  an extra mirror. Rotation is the Y-down `x cos + y sin`, `-x sin + y cos`
  matrix.

## 6. Rendering technology assessment

| Criterion | egui painter 2D | custom wgpu 3D | VTK |
|---|---|---|---|
| 2D PCB overlay precision | excellent | overkill | possible but heavy |
| depth-tested board | not applicable | yes | yes |
| GPU MSAA | egui's own | controlled by us | yes |
| simulation field meshes | limited | strong extension path | strongest |
| native integration | direct | direct | large C++ embedding |
| license | MIT/Apache | MIT/Apache | BSD-3 |
| current product fit | selected | selected | future optional export/engine |

For future thermal/EM fields we can generate meshes or textures in normalized
result space and feed them through the same wgpu scene path. If volumetric
analysis grows beyond the custom renderer's scope, VTK export/VTU is a lower
risk first step than embedding all of VTK into the desktop binary.

## 7. Cross-platform and packaging status

- Development/verification: Fedora 44, Wayland/X11, Rust stable 1.101.0.
- Code uses portable Rust plus wgpu/rfd; no OS-specific APIs in the domain or
  rendering logic.
- A desktop entry and local install script are supplied for Linux.
- A release build can be produced with `cargo build --release`; no signed
  Linux/Windows/macOS installer, AppImage, MSIX or `.app` bundle is produced
  yet.
- CI should add `cargo fmt --check`, tests, clippy and at least one Linux package
  smoke build before a public stable release.
- Windows/macOS require real-machine verification of wgpu backends, file
  dialogs, drag/drop and keyboard conventions.

## 8. Runtime requirements

- A working Vulkan (or supported GL) graphics stack for wgpu. A software
  rasterizer can run but is not recommended for large boards.
- A desktop portal for native file pickers on Linux; drag-drop and CLI paths
  remain usable if the portal is unavailable.
- No network connection, database, AI service or external solver installation is
  needed for the current feature set. The first-order thermal/SI models are
  compiled into the application; optional full-physics adapters are future work.

## 9. Upgrade policy

- Keep UI crates (`eframe`, `egui`, `egui-wgpu`, `wgpu`) in lockstep; egui
  version determines wgpu major. Do not bump one in isolation.
- Read the local crate source or current official docs for egui/wgpu APIs before
  coding; several online examples still show pre-0.38 patterns.
- Re-run the full test suite and capture screenshots after UI/render upgrades.
- Audit new dependencies for license compatibility before adding them.
