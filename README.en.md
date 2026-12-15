# ZoneKit

Free-canvas window zones for Windows — written in Rust (raw Win32 FFI, tiny-skia raster, no runtime deps).

## Install

**Installer (recommended)** — download `ZoneKit-Setup-0.2.0.exe` from [Releases](../../releases/latest) and run it.
It installs per-user into `%LOCALAPPDATA%\Programs\ZoneKit`, registers two scheduled tasks
(`ZoneKit`: at logon, `--watchdog`; `ZoneKit-Watch`: every minute) and starts the app.

**Portable zip** — unzip `ZoneKit-0.2.0-win-x64-portable.zip`, then in an **elevated PowerShell**:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
# add -Elevated to run the tasks with highest privileges (lets it drag admin-owned windows)
# uninstall: powershell -ExecutionPolicy Bypass -File .\uninstall.ps1
```

## Usage

| Action | Behavior |
|---|---|
| Hold **Shift** (or Alt / Ctrl / right mouse button — configurable) and drag a window | Canvas appears, the zone whose centre is closest to the pointer highlights; release to snap |
| **Win + Left / Right** | Move the active window to the nearest zone in that direction |
| Right-click the tray icon (notification area `^`) | Open config · Reload config · Preview canvas (3 s) · Check for updates (opens Releases) · Quit |

- Config: `%LOCALAPPDATA%\zonekit\config.toml` — zones are `[[zones]]` with `x, y, w, h` in 0..1 (proportional, adapts to resolution and DPI).
- Per-monitor layouts: optional `[monitor_layouts]` map keyed by device name (`"DISPLAY1"`, `"\.\DISPLAY1"`) or `"default"`.
- Log: `%LOCALAPPDATA%\zonekit\zonekit.log` (rotated to `zonekit.log.1` above 2 MiB; crash dumps `crash-*.dmp` in the same folder).
- Requires Windows 10 1809+ / Windows 11, x64.

## Build

```bash
cargo build --release        # MSVC (CI) or GNU toolchain
cargo test                   # unit tests
```

Diagnostics: `zonekit.exe --check`, `--selftest 3`, `--pick X Y`, `--gpu-probe`.

CI: pushing a `v*` tag runs `.github/workflows/release.yml` (MSVC build → Inno Setup installer → portable zip → GitHub Release).

## Known limitations

- Raster is CPU (tiny-skia): hit-switch ≈ 1 µs, base warm ≈ 30–120 ms. GPU (Direct2D) is only probed via `--features gpu`, not wired.
- Dragging windows of elevated processes requires the scheduled task to run as **Highest** (`install.ps1 -Elevated`).
- Hooks need an interactive desktop session. On RDP disconnect the process stays alive and resumes on reconnect;
  switching to a *different* session (e.g. console login) needs a new instance there.
- No settings GUI yet — edit `config.toml` (tray → Open config / Reload config).

## License

MIT
