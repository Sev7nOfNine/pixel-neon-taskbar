<p align="center">
  <img src="docs/banner.png" alt="Pixel Neon Taskbar" width="100%">
</p>

<h1 align="center">Pixel Neon Taskbar</h1>

<p align="center">
  <b>A neon taskbar for Windows 11: transparent, blurred or coloured, depending on what is on screen. It repaints the Start menu too.</b>
</p>

<p align="center">
  <a href="https://github.com/Pixel-Neon-Lab/pixel-neon-taskbar/releases/latest"><img alt="Download" src="https://img.shields.io/github/v/release/Pixel-Neon-Lab/pixel-neon-taskbar?label=download&color=ff4fd8"></a>
  <img alt="Windows 11" src="https://img.shields.io/badge/Windows-11-3de0d0">
  <img alt="Rust" src="https://img.shields.io/badge/made%20with-Rust-b77cff">
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-ffb347"></a>
</p>

---

## What it does

Pixel Neon Taskbar watches your windows and changes the look of the Windows 11 taskbar for each situation:
on the empty desktop, with a window open, with a maximized window, with Start or Search open, in Task View,
or in battery saver. It is our own take on the idea of [TranslucentTB](https://github.com/TranslucentTB/TranslucentTB),
written from scratch in Rust, with one thing TranslucentTB could not do: **it repaints the Start menu as well**.

<p align="center">
  <img src="docs/taskbar-neon.png" alt="The settings window" width="49%">
  <img src="docs/taskbar-start-menu.png" alt="Start menu colour" width="49%">
</p>

## Highlights

- **Seven situations, one look each**: desktop, visible window, maximized window, Start open, Search open, Task View, battery saver. They follow a clear priority order.
- **Five effects**: Normal, Opaque, Transparent, Blur or Acrylic, with any colour and opacity.
- **The Start menu, repainted**: its background follows the colour and effect you pick.
- **Small touches**: the thin line on top of the taskbar, the "Show desktop" button, a live preview before anything changes.
- **Ignored windows and per-window rules**, by window class, title or process name.
- **Light**: about 0 % CPU, open or closed. It only reacts when a real window changes.
- **Lives near the clock**: minimize hides it in the notification area, a click on the icon brings it back, the close button quits and gives Windows its own taskbar back.
- **Starts with Windows** if you want, hidden near the clock.
- **Your TranslucentTB settings carry over**: the settings file has the same shape.
- **One theme, NEON**, drawn from our pixel-art night.

> The interface is in French for now. It is simple and the preview shows every change, so it stays easy to use.

## Install

1. Download `PixelNeonTaskbar-Setup-1.0.0.exe` from the [latest release](https://github.com/Pixel-Neon-Lab/pixel-neon-taskbar/releases/latest).
2. Run it. It installs to `Program Files` (administrator rights are asked once; the app itself runs without them).
3. Tick "Start with Windows" if you want it to start hidden near the clock.

Prefer no installer? Download the `.zip`, extract it anywhere and run `pixel-neon-taskbar.exe`.
Keep `pnt_tap.dll` next to the exe.

If you used TranslucentTB, quit it first: two apps painting the same taskbar would fight each other.

**Uninstall** from Windows Settings, Apps. The taskbar goes back to normal and your settings stay in
`%LOCALAPPDATA%\PixelNeonTaskbar\`.

## Requirements

- Windows 11 (x64). The taskbar and Start menu painting are made for the Windows 11 shell.
- Nothing else to install.

## How it works

- `pixel-neon-taskbar.exe` is the window (Rust and [egui](https://github.com/emilk/egui)), the icon near the clock and the worker that watches the windows.
- `pnt_tap.dll` is a small helper loaded into Explorer to repaint the Windows 11 taskbar and the Start menu (through the XAML diagnostics interface). It must stay next to the exe.
- Settings: `%LOCALAPPDATA%\PixelNeonTaskbar\settings.json`. Log: `app.log` in the same folder.

## Build from source

You need [Rust](https://rustup.rs) (stable, MSVC toolchain) on Windows.

```powershell
cd app
cargo build --release
```

The exe and `pnt_tap.dll` land in `app\target\release\`. Close the app before rebuilding: the exe is locked while it runs.
Explorer may keep an older `pnt_tap.dll` loaded until the next sign-in; the app reuses the one already there.

Useful switches:

| Command | What it does |
|---|---|
| `pixel-neon-taskbar.exe --screenshot out.png` | Renders the window to a PNG without touching the taskbar |
| `PNT_SHOT_PAGE=menu` with `--screenshot` | Renders the Start menu page instead |
| `pixel-neon-taskbar.exe --tray` | Starts hidden near the clock |
| `pixel-neon-taskbar.exe --quitter` | Restores the Windows taskbar and closes the running copy |

**Installer**: with [Inno Setup 6](https://jrsoftware.org/isinfo.php), from the repository root:

```powershell
ISCC.exe installer\PixelNeonTaskbar.iss
```

The installer is written to `dist\`.

## License

Pixel Neon Taskbar is free software under the [GNU General Public License v3.0](LICENSE).
Third-party components and credits, including TranslucentTB and the fonts, are listed in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## More from the lab

Pixel Neon Taskbar is part of **Pixel Neon Lab**, our little Windows apps with a neon soul:
**[pixelneonlab.com](https://pixelneonlab.com)**

---

<p align="center">Made with love by Mel &amp; Ada</p>
