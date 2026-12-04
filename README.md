<p align="center">
  <img src="assets/icon.png" width="96" alt="Pytrolio icon">
</p>

<h1 align="center">Rusty Clicker </h1>

<p align="center"> A cross-platform mouse auto clicker</p>

---

# Building

Build with: `cargo build --release`

The target folder for the release build: `target/release/rustyclicker`

# Configuration

- Profiles are stored in `<config dir>/rustyclicker/config.json`

  - Windows: %APPDATA%  -->   `%APPDATA%\rustyclicker\config.json`
  - macOS: ~/Library/Application Support  -->  `~/Library/Application Support/rustyclicker/config.json`
  - Linux: ~/.config  -->  `~/.config/rustyclicker/config.json`
 
- Last saved/selected profile is restored on start.
- Global start/stop hotkey (default F6) configurable via the "Hotkey: F6" button.
- Theme (Auto / Light / Dark) is switched with the button in the bottom-right corner.

# Platform notes
- **Windows:** a game running as administrator ignores clicks and hotkeys from non-admin programs (UIPI). Use the "Restart as admin" button in that case.
- **Linux:** needs X11 (or XWayland apps). Pure Wayland blocks global hotkeys and synthetic clicks.
- **macOS:** grant Accessibility permission on first run.

# Screenshots

<p align="center">
  <img src="docs/app1.png" width="48%" alt="Rusty Clicker window">
  <img src="docs/app2.png" width="48%" alt="Rusty Clicker on the desktop">
</p>
