# Packaging

## Current Linux local install

`scripts/install-local.sh` builds the release binary and installs for the
current user:

- `~/.local/bin/circuitscope`
- `~/.local/share/applications/navilect-circuitscope.desktop`
- `~/.local/share/icons/hicolor/256x256/apps/navilect-circuitscope.png`

Set `PREFIX=/opt/navilect` (or another writable prefix) for a different install
location. This is a convenience installer, not a signed distro package.

```bash
scripts/install-local.sh
~/.local/bin/circuitscope /path/to/project.kicad_pro
```

The generic template uses `Exec=circuitscope %f` for system packages. The
local installer substitutes the absolute installed binary path in both `Exec`
and `TryExec`, because GNOME Shell's launcher PATH often does not include
`~/.local/bin`. This keeps the menu entry discoverable and launchable.

## Fedora/development requirements

See [../DEPENDENCIES.md](../DEPENDENCIES.md). Runtime needs a working Vulkan or
supported GL stack and an XDG desktop portal for the native file picker.

## Release packaging (not yet delivered)

Not implemented yet:

- Fedora RPM / flatpak / AppImage
- Windows MSIX/NSIS installer
- macOS `.app`, signing and notarization
- Reproducible builds and release signing
- CI build artifacts

Cross-platform verification is a roadmap item. Do not describe existing builds
as signed or redistributable packages.
