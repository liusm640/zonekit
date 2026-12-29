# ZoneKit

Free-canvas window zones for Windows — written in Rust (raw Win32 FFI, tiny-skia raster, no runtime deps).

## Install

**Installer (recommended)** — download `ZoneKit-Setup-0.3.18.exe` from [Releases](../../releases/latest) and run it.
It installs per-user into `%LOCALAPPDATA%\Programs\ZoneKit`, registers two scheduled tasks
(`ZoneKit`: at logon, `--watchdog`; `ZoneKit-Watch`: every minute) and starts the app.

**Portable zip** — unzip `ZoneKit-0.3.18-win-x64-portable.zip`, then in an **elevated PowerShell**:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
# add -Elevated to run the tasks with highest privileges (lets it drag admin-owned windows)
# uninstall: powershell -ExecutionPolicy Bypass -File .\uninstall.ps1
```

## Auto-update (disabled by default)

`[update] enabled = false`, `check_interval_hours = 6`. Turn it on manually in the settings page → 更新 / Update card.
When enabled, about 25 seconds after start (then every N hours) ZoneKit queries the
latest GitHub Release (`api.github.com/repos/liusm640/zonekit/releases/latest`) with the system `curl.exe`. When a newer
version is found it downloads the portable zip, extracts `zonekit.exe` (via `tar.exe`), and a hidden PowerShell script
renames the running exe, copies the new one in place, creates `zonekit.takeover`, starts the new instance (which takes over
and terminates the old ones) and restarts the watchdog (`--watchdog`). Every updater child process (curl / tar / PowerShell)
is started with `CREATE_NO_WINDOW`, so no console window flashes.
`zonekit.exe --update-check` checks manually; the tray "检查更新" item still opens the Releases page.

## Settings UI

Right-click the tray icon → **设置…（浏览器）** (or run `zonekit.exe --settings`): a local settings page served on
`127.0.0.1` (random port, only while ZoneKit runs). Edit zones (live preview), trigger, hotkeys, canvas
colors/opacity/border/radius, shadow, badge, behavior (excluded processes, fullscreen/maximized handling) and
renderer backend; **保存并应用** backs up the old file to `config.toml.bak` and reloads immediately.

## Canvas and zones use the work area (taskbar excluded)

Zones are relative 0..1 over the **monitor work area** (`rcWork`, above the taskbar) — a 0..1 zone snaps a window to
the whole area above the taskbar; the taskbar is not counted in the zones, so a snapped window is never covered by
the taskbar. The overlay canvas is sized to the work area as well.

**Right-click again to close the canvas**: while the canvas is visible during a drag, pressing the trigger again (right
button / Alt / Shift) hides the canvas and cancels snapping for that drag (releasing leaves the window where it is);
pressing once more shows it again. A right click also dismisses the 3-second preview canvas.

## Settings preview / snap exactness

- The settings page live preview now uses the **real monitor aspect** (`/api/screen`) and draws each zone's fill
  edge-to-edge with the border inset half a stroke, so a 0..1 zone fills the preview with no 1px gap and adjacent
  zones overlap instead of leaving seams.
- "预览画布" highlights the largest zone (usually the 0..1 full zone), so the desktop preview lights up the whole screen.
- `snap_to` nudges once more when the result is within 2px, closing 1-2px slivers at the screen edge.

## Browser tabs / custom title bars

Chrome / Edge / Electron draw their own title bar; the top strip holds tabs. When a trigger is configured
(`trigger.key` is not `none`, or `trigger.right_click_too = true`), ZoneKit watches left-button presses in the
top strip (≈42px × DPI, `HTCLIENT` hit-test):

- **Left-drag a tab without any trigger → native browser tab drag** (reorder tabs, tear a tab off into a new window).
  After a tiny movement threshold ZoneKit hands the press back to the browser (a fresh left-down is injected at the
  current cursor position); the browser then owns the drag until release.
- **Trigger pressed during that drag** (right button, Alt / Shift, including before the handoff) → ZoneKit cancels the
  browser's tab drag (posts `Esc` to the browser window — the tab returns to its window, verified on Edge), and takes
  over as a custom window drag (`SetWindowPos` follows the cursor). The canvas appears and the window snaps on release.
  Same result when the trigger is already held when the left button goes down (no handoff happens then).
- **Click a tab without dragging** → a normal left click is replayed, so tab switching works.
- **Right-button trigger** (`trigger.key = "right_click"` or `right_click_too = true`): hold the right button and drag the
  tab strip / title bar to move + snap the window; a right press without movement replays a right click on release,
  so the tab context menu still opens (no menu while dragging).
- Maximized windows are restored first and follow proportionally; standard title bars (HTCAPTION) keep native dragging.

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

- Raster: Direct2D (GPU) by default for zone shapes (`renderer.backend = "gpu"`), tiny-skia CPU as fallback / when shadow is enabled; hit-switch ≈ 1 µs, base warm ≈ 30–120 ms.
- Dragging windows of elevated processes requires the scheduled task to run as **Highest** (`install.ps1 -Elevated`).
- Hooks need an interactive desktop session. On RDP disconnect the process stays alive and resumes on reconnect;
  switching to a *different* session (e.g. console login) needs a new instance there.

## License

MIT
