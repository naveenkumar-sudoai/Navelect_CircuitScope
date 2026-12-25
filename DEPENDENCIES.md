# Dependencies

> Snapshot 2026-12-25. The exact resolved graph is in `Cargo.lock`.
> `cargo tree` and `cargo metadata --format-version 1` are authoritative.

## 1. Direct Rust dependencies

### `cs-core` (`circuitscope-core`)

| Crate | Version | License | Purpose |
|---|---:|---|---|
| `serde` (derive) | 1.0.230 | MIT OR Apache-2.0 | Serialisable board model for future project files |

### `cs-kicad` (`circuitscope-kicad`)

| Crate | Version | License | Purpose |
|---|---:|---|---|
| `csv` | 1.4.0 | Unlicense OR MIT | CSV/TSV BOM parsing with delimiter handling |
| `calamine` | 0.41.0 | MIT | XLSX/XLSM/XLS/ODS BOM workbook parsing |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | Validate/read `.kicad_pro` metadata safely |
| `thiserror` | 2.0.24 | MIT OR Apache-2.0 | Import/project error types |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | Temporary netlist-export files and test fixtures |

### `cs-analysis` (`circuitscope-analysis`)

| Crate | Version | License | Purpose |
|---|---:|---|---|
| `csv` | 1.4.0 | Unlicense OR MIT | LTspice CSV/TSV waveform import |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | Operating-profile/loss-entry serialization |
| `thiserror` | 2.0.24 | MIT OR Apache-2.0 | Thermal/signal/power readiness and geometry errors |
| `tempfile` (dev) | 3.27.0 | MIT OR Apache-2.0 | Temporary test fixtures |

Workspace-local dependency: `circuitscope-core`.
Dev dependencies: `circuitscope-kicad` (deterministic board fixtures) and
`tempfile`.

The crate is first-party analysis code. It does not bind or link an external
solver or its file formats.

### `cs-engines` (`circuitscope-engines`)

| Crate | Version | License | Purpose |
|---|---:|---|---|
| `serde` | 1.0.230 | MIT OR Apache-2.0 | Adapter request/result serialization |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | KiTherm environment/project/result JSON |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | Private temporary KiTherm workspaces |
| `thiserror` | 2.0.24 | MIT OR Apache-2.0 | Structured adapter/process errors |

This crate only invokes external tools; it does not link or vendor their
libraries. KiTherm is GPL-3.0-or-later and SPARTA is AGPL-3.0 and remain
runtime external dependencies. Poppler `pdftotext` is an optional external
document tool for local datasheet text and is also not linked or bundled. An
optional AI command is entirely user-supplied; no AI provider SDK, model or
network client is linked or bundled.

### `cs-app` (`circuitscope` binary/library)

| Crate | Version | License | Purpose |
|---|---:|---|---|
| `eframe` | 0.38.1 | MIT OR Apache-2.0 | Native window, egui integration, wgpu render state |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT | Pod vertex/uniform buffers |
| `glam` | 0.34.4 | MIT OR Apache-2.0 | Vectors, matrices, camera rays |
| `earcutr` | 0.5.0 | ISC | Polygon triangulation with holes |
| `rfd` | 0.15.4 | MIT | Native open-file/folder dialogs |
| `image` | 0.25.10 | MIT OR Apache-2.0 | Decode app icon, encode PNG screenshots |
| `env_logger` | 0.11.13 | MIT OR Apache-2.0 | Runtime logging |
| `log` | 0.4.35 | MIT OR Apache-2.0 | Logging facade |

Workspace-local direct dependencies:

- `circuitscope-core` from `crates/cs-core`
- `circuitscope-kicad` from `crates/cs-kicad`
- `circuitscope-analysis` from `crates/cs-analysis`
- `circuitscope-engines` from `crates/cs-engines`

### Significant transitive dependencies

These are pulled by the UI/render stack, not selected by our code directly:

- `egui` 0.38.1 — MIT OR Apache-2.0
- `egui-wgpu` 0.38.1 — MIT OR Apache-2.0
- `wgpu` 30.0.2 — MIT OR Apache-2.0
- `winit` 0.30.13 — Apache-2.0
- `ashpd` 0.11.1 — MIT (XDG portal file dialog on Linux)
- other `wgpu`/`naga`/`winit`/`image` transitive crates — see `Cargo.lock`.

No GPL/AGPL solver or third-party application code is linked into the
application at this stage. The thermal and first-order signal models are
first-party Rust code. Do not add a GPL/AGPL crate/binary to the application
without an explicit licensing decision.

## 2. Bundled assets

| Asset | License | Location |
|---|---|---|
| Inter Regular / SemiBold | SIL Open Font License 1.1 | `crates/cs-app/assets/fonts/` |
| JetBrains Mono Regular Nerd Font build | SIL Open Font License 1.1 | `crates/cs-app/assets/fonts/` |
| Inter OFL text | OFL 1.1 | `crates/cs-app/assets/fonts/OFL-Inter.txt` |
| JetBrains Mono OFL text | OFL 1.1 | `crates/cs-app/assets/fonts/OFL-JetBrainsMono.txt` |
| Navelect CircuitScope icon | Navelect-generated asset | `crates/cs-app/assets/icon.png` |

The JetBrains Mono file is a Nerd Font build used for glyph fallback. Confirm
the Nerd Fonts patch provenance before redistributing if this matters to your
release process; the underlying JetBrains Mono is OFL-1.1.

## 3. System requirements

### Build-time on Fedora (primary environment)

Typical packages:

```bash
sudo dnf install gcc gcc-c++ pkgconf-pkg-config \
  libxcb-devel libxkbcommon-devel wayland-devel \
  openssl-devel vulkan-loader mesa-vulkan-drivers \
  xdg-desktop-portal xdg-desktop-portal-gnome
```

`eframe` documents the core X11/GL build dependencies as
`libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
libssl-dev` on Debian-family systems. Package names vary; they correspond to
the Fedora packages above. `gtk3-devel` is not required by this build because
`rfd` uses the XDG portal backend, but it may be needed if the project switches
`rfd` to its GTK backend.

### Runtime

- Vulkan loader + a working ICD (Mesa RADV/ANV, proprietary, or `llvmpipe` for
  slow software fallback).
- Wayland or X11 desktop. `winit` supports both; the tested session was a
  GNOME/Wayland desktop.
- XDG desktop portal and a backend (GNOME/KDE) for the native file dialog.
  Drag/drop and CLI paths work without it.
- No web browser, Node.js, Python, KiCad installation, Java, database server or
  network connection is required for the core board/SI/loss feature set.
  Optional schematic connectivity uses an installed `kicad-cli` (KiCad's
  non-GUI command-line tool); its absence is reported, not fatal.
- Optional higher-fidelity 3D thermal uses an installed `kicad-thermal`
  (KiTherm) with Gmsh and a solver (SPARTA or SciPy); Elmer is optional through
  KiTherm. These binaries are not bundled or linked.
- Optional switching-loop extraction uses an installed `fasthenry`
  (`CIRCUITSCOPE_FASTHENRY` override) on a user-entered U-loop. FasterCap and
  openEMS are not installed or integrated; no capacitance/coupling/full-wave
  numbers are produced.

### Build-time on Windows/macOS (planned, not verified here)

- Rust stable 1.95+ and a C toolchain for native crates.
- GPU drivers supporting the wgpu backend (DX12/Vulkan/Metal).
- Windows: MSVC toolchain; no extra GTK packages.
- macOS: Xcode command-line tools; Metal support.
- CI and installer verification are future work.

## 4. Updating and auditing dependencies

```bash
cargo update                       # update Cargo.lock within semver
cargo tree -p circuitscope         # inspect actual graph
cargo metadata --format-version 1  # license metadata / provenance
cargo check --workspace
cargo test --workspace
```

Recommended before public release:

```bash
cargo install cargo-deny
cargo deny init
cargo deny check licenses advisories bans sources
```

`cargo-deny` is not configured yet; that is a release-readiness task.

Policy:

1. Prefer MIT/Apache/BSD/ISC/Zlib/OFL-compatible dependencies.
2. Keep solver/GPL/AGPL components in isolated external processes unless the
   project’s license and distribution model explicitly permit linking.
3. Record any dependency with unclear or custom terms in
   [SIMULATION_ENGINES.md](SIMULATION_ENGINES.md) and
   [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) before adoption.
4. Do not use a crate merely because it publishes a license string; read the
   actual license file for non-standard terms (e.g. meshers with commercial
   restrictions).
5. Keep the application usable without downloading optional solver/component
   data at runtime.

## 5. Known external-tool dependencies (optional, not bundled)

The external simulation/document tools are optional:

- KiTherm / Gmsh / SPARTA / Elmer (thermal)
- FastHenry2 / FasterCap (parasitics)
- openEMS and/or Palace (electromagnetic)
- Poppler `pdftotext` (local datasheet text; reference only)
- User-configured AI command (optional, not bundled; no model is installed)

Their licenses, status and integration notes are in
[SIMULATION_ENGINES.md](SIMULATION_ENGINES.md). None is required for 0.1.0.
FastHenry and optional KiTherm are installed and integrated in this
environment; FasterCap, openEMS, Palace and Elmer are not installed.
