# Mixer

**English** | [Español](README.md)

A lightweight, account-free per-channel audio mixer for Windows 11: group your apps into channels (games, chat, music...) and control each channel's volume, mute and output device. A simple alternative to SteelSeries GG/Sonar.

The interface is in Spanish.

![Mixer, dark theme](docs/screenshots/mixer-dark.png)

![Mixer, light theme](docs/screenshots/mixer-light.png)

## Features

- **Channels** with their own volume, mute and output device. Three sample channels are included (En juego, Chat, Medios); you can create, rename, recolor, reorder and delete them.
- **Master**: an overall volume and mute applied on top of every channel.
- **Drag apps** that are playing audio from one channel to another (or back to "Sin asignar", unassigned). Mixer remembers each app's channel by its executable.
- **Level meters** per channel (only while the window is visible).
- **Tray icon** with: Open Mixer, Mute all, Start with Windows, Start minimized, Settings..., Check for updates..., Reset Windows audio... and Quit.
- **Closing the window hides it** to the tray; Mixer keeps working. To exit completely: Quit in the tray menu.
- **Dark and light theme**.
- **Signed updates**, only when you choose "Buscar actualizaciones..." (Check for updates). There are no automatic checks.
- **Remembers everything** (channels, assignments, settings, window size and position) in `config.json`, with an automatic backup copy.
- Single instance: opening Mixer again shows the existing window.

## Install

1. Download `Mixer_<version>_x64-setup.exe` from [GitHub Releases](https://github.com/blazzito/mixer/releases/latest).
2. Run it. It installs for your user only and does not ask for administrator rights.

The installer is not code-signed, so Windows SmartScreen may show a warning. To continue: **More info → Run anyway**.

By default Mixer starts with Windows and starts minimized to the tray; both options can be changed from the tray or from Settings.

**Requirements:** 64-bit Windows 11. The window uses the Mica effect, which only exists on Windows 11.

## Privacy and security

- **No telemetry** and no accounts.
- **No network**, except when you choose "Check for updates...": it then reads `latest.json` from the latest GitHub release and, if you accept the update, downloads the installer. The updater verifies the installer's signature against the public key built into the app before running it.
- **What it writes on your computer:**
  - `%APPDATA%\Mixer\` (`config.json`, its backup `config.json.bak`, and logs in `logs\`, at most 5 files of 1 MB).
  - The `Mixer` value in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (Start with Windows). Turning the option off also deletes its entry in `...\Explorer\StartupApproved\Run`. The uninstaller removes both.
  - It never writes to `HKLM`.
- **No administrator rights, drivers or services.** It does not install virtual audio devices.
- **Does not touch other processes:** no code injection, no reading their memory. For each app it only queries its executable path (with `PROCESS_QUERY_LIMITED_INFORMATION`) to show its name and icon.
- **Does not record audio.** The meters only read the peak level that Windows exposes.
- **Undocumented interface:** to send each app to an output device, Mixer uses `IAudioPolicyConfigFactory`, an undocumented Windows interface. This is the same approach used by other open-source tools such as EarTrumpet. All of its use is isolated in [`src-tauri/src/audio/policy.rs`](src-tauri/src/audio/policy.rs).
- The app's web UI has no access to files, shell, network or opening links: only to Mixer's own commands ([`capabilities/default.json`](src-tauri/capabilities/default.json)).

## How it works

Windows remembers, for each app, which output device it should play on and at what volume. Mixer does not process audio: when an app is in a channel, Mixer sets the channel's device as the app's output and sets its audio session volume to `master × channel` (0 if either is muted). When an app goes back to "Sin asignar", it returns to the default device at 100%.

If something ends up in a strange state, **Reset Windows audio...** returns every app to the Windows default output.

## Build from source

Prerequisites:

- [Node.js](https://nodejs.org/) (LTS)
- [Rust](https://rustup.rs/) stable with the MSVC toolchain (`x86_64-pc-windows-msvc`) and the Visual Studio Build Tools (C++)
- WebView2

```powershell
npm ci
npm run tauri dev      # development
npm run tauri build    # installer in src-tauri\target\release\bundle\nsis\
```

Checks:

```powershell
npm run check

cd src-tauri
cargo clippy --all-targets -- -D warnings
cargo test
cargo audit            # cargo install cargo-audit
cargo deny check       # cargo install cargo-deny
```

## Releasing (maintainer)

1. Bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json` (all three must match).
2. Commit and push to `main`.
3. Run:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\scripts\release.ps1 -Notes "What changed"
   ```

The script builds and signs the installer, generates `latest.json` and creates the `v<version>` release on GitHub. The signing key lives outside the repository (`%USERPROFILE%\.tauri\mixer.key`) and never goes into git.

## License

MIT.
