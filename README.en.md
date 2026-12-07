# Mixer

**English** | [Español](README.md)

A lightweight, account-free per-channel audio mixer for Windows 11: group your apps into channels (games, chat, music...) and control each channel's volume, mute and output device. A simple alternative to SteelSeries GG/Sonar.

The interface is in Spanish.

![Mixer, dark theme](docs/screenshots/mixer-dark.png)

![Mixer, light theme](docs/screenshots/mixer-light.png)

## Features

- **Channels** with their own volume, mute and output device. Three sample channels are included (En juego, Chat, Medios); you can create, rename, recolor, reorder and delete them.
- **Master**: the Windows volume and mute of the default output device. It stays in sync with Windows both ways: if you change it with a volume dial or the volume keys (with no channel marked for the dial), Mixer follows. Channels that play on another device are not affected by it.
- **Volume dial to a channel**: with a channel's knob button, your headset's or keyboard's volume dial (the volume keys) moves that channel instead of the Windows volume. Click again to give it back to the Master.
- **Microphone**: a column with the Windows default microphone (you can switch it from there), its volume and mute, a level meter, "Listen to this device", and the apps that are using it, which light up while they receive your voice.
- **Microphone hotkey**: a key or combination you choose, with three modes (push to talk, toggle mute and push to mute), an optional short sound and an on-screen notice that does not take focus away from your game.
- **On-screen notices**: when you mute or unmute the microphone with the hotkey, and when the dial changes a channel's volume (a big number with the channel below). They never take focus or receive clicks; in Settings you choose where they appear and which ones are shown.
- **Quick mixer**: one click on the tray icon opens a small window next to it with the Master and the channels (volume and mute). Double click opens the full Mixer.
- **Drag apps** that are playing audio from one channel to another (or back to "Sin asignar", unassigned). Mixer remembers each app's channel by its executable.
- **Level meters** per channel, for the Master and for the microphone (only while the window is visible).
- **Tray icon** with: Open Mixer, Quick mixer, Mute Master, Start with Windows, Start minimized, Settings..., Check for updates..., Reset Windows audio... and Quit.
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
  - `%APPDATA%\Mixer\` (`config.json`, its backup `config.json.bak`, and logs in `logs\`, at most 5 files of 1 MB). A file that cannot be read is set aside as `<name>.dañado` instead of being deleted. The development build uses `%APPDATA%\Mixer-dev\`.
  - The `Mixer` value in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (Start with Windows). Turning the option off also deletes its entry in `...\Explorer\StartupApproved\Run`. The uninstaller removes both.
  - It never writes to `HKLM`.
- **No administrator rights, drivers or services.** It does not install virtual audio devices.
- **Does not touch other processes:** no code injection, no reading their memory. For each app it only queries its executable path (with `PROCESS_QUERY_LIMITED_INFORMATION`) to show its name and icon.
- **Does not record audio.** The meters only read the peak level that Windows exposes.
- **Only the volume keys.** For the dial to move a channel, Mixer registers volume up, volume down and mute as Windows hotkeys (`RegisterHotKey`) only while a channel is marked. Windows only tells it about those three keys: Mixer never sees any other key. It lives in [`src-tauri/src/audio/volume_keys.rs`](src-tauri/src/audio/volume_keys.rs).
- **Microphone hotkey without watching your keyboard.** The hotkey you choose is registered with `RegisterHotKey`: Windows only tells Mixer about that combination. To know when you release it (in the hold modes), while it is held Mixer checks the state of that key and no other. It lives in [`src-tauri/src/audio/mic_hotkey.rs`](src-tauri/src/audio/mic_hotkey.rs).
- **Microphone opened without reading the audio.** Windows only computes a microphone's level while something has it open. So, while the Mixer window is focused, Mixer opens it without ever requesting the audio samples: it cannot hear, record or save anything. Windows then shows its "microphone in use" icon. Microphones that Windows reports as Bluetooth are not opened, because that would switch the headset to call mode.
- **Undocumented interface:** to send each app to an output device, Mixer uses `IAudioPolicyConfigFactory`, an undocumented Windows interface. This is the same approach used by other open-source tools such as EarTrumpet. All of its use is isolated in [`src-tauri/src/audio/policy.rs`](src-tauri/src/audio/policy.rs). To change the default microphone and "Listen to this device" it uses another one, `IPolicyConfig` (the one behind the Windows Sound control panel), isolated in [`src-tauri/src/audio/device_policy.rs`](src-tauri/src/audio/device_policy.rs).
- The app's web UI has no access to files, shell, network or opening links: only to Mixer's own commands ([`capabilities/default.json`](src-tauri/capabilities/default.json)).

## How it works

Windows remembers, for each app, which output device it should play on and at what volume. Mixer does not process audio: when an app is in a channel, Mixer sets the channel's device as the app's output and sets its audio session volume to the channel's volume (0 if it is muted). The Master is the Windows volume of the default output, which Windows applies on top. When an app goes back to "Sin asignar", it returns to the default device at 100%.

If something ends up in a strange state, **Reset Windows audio...** returns every app to the Windows default output.

## Improving your microphone

Mixer does not process audio, so it cannot remove noise from or equalize your microphone: that needs a filter installed in the system, which requires administrator rights. If you want it, these free tools work fine alongside Mixer:

- [Equalizer APO](https://sourceforge.net/projects/equalizerapo/): a system-wide equalizer that also works on microphones. During setup you choose which devices it applies to (and the computer restarts).
- [Peace](https://sourceforge.net/projects/peace-equalizer-apo-extension/): a graphical interface for Equalizer APO, with presets and a visual equalizer.
- [noise-suppression-for-voice](https://github.com/werman/noise-suppression-for-voice): noise suppression with RNNoise. It loads as a VST plugin inside Equalizer APO on the microphone; its page explains how.

They are installed separately and are projects by other authors (under GPL or similar licenses); Mixer does not bundle or control them. Whatever you set up in them applies to the Windows microphone, and Mixer keeps seeing and managing that same microphone.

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
