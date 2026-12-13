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
- **On-screen notices**: when you mute or unmute the microphone with the hotkey, and when the dial changes a channel's volume (a big number with the channel below), and when a device is connected or disconnected (it says where the sound goes). They never take focus or receive clicks; in Settings you choose where they appear and which ones are shown.
- **Enhance sound** (improve sound): Mixer's own effect on an output (headphones, speakers) for everything that plays through it: a large equalizer with presets, volume leveling (night mode), a volume boost up to 300% and ear protection with the ceiling you choose, with meters. See [Enhance sound](#enhance-sound).
- **Settings in sections**: General, Microphone, Notices, Devices (each microphone and output with its state, Enhance voice or Enhance sound, and the disabled or disconnected ones) and About.
- **Enhance voice** (improve voice): Mixer's own effect on your microphone, for every app. It removes background noise, filters low rumble, closes the mic when you are not talking (gate), equalizes (a large editor with presets and your live voice), softens harsh "s" sounds, levels your voice and limits it so it never clips. Per-microphone settings, your own presets and meters for each stage. See [Enhance voice](#enhance-voice).
- **Quick mixer**: one click on the tray icon opens a small window next to it with the Master and the channels (volume and mute). Double click opens the full Mixer.
- **Device priority**: each channel has its own sorted list of outputs and plays on the first connected one; if it's unplugged, the next one takes over, and it goes back when you plug it in again. Sort it by dragging the bars on each row (or with the arrow keys); clicking a device puts it first. Microphones work the same way, with a single list.
- **Recognizes your devices**: if Windows registers your headphones or microphone again with another code (after an update, or on another USB port), Mixer knows they're the same and keeps their channels and their place in the list. If there are two alike and it can't tell them apart, it changes nothing.
- **Disable devices** from the output and microphone lists: the X disables it in Windows (like the Sound control panel) and moves it to the "Disabled" group, where the ✓ enables it again.
- **Disconnected devices stay visible**: Mixer remembers the outputs and microphones it has seen. When one is unplugged it keeps its place in the list, in yellow and with a warning, and is used again when it returns; its X forgets it.
- **Apps go to their channel on their own**: Mixer recognizes games (by their Steam, Epic, Riot, Xbox, GOG, EA, Ubisoft, Rockstar or Amazon folder), chat, browsers and music/video, and sends new apps to the channel that takes that type (chosen in each channel's editor, "Automatic apps"). If you move an app by hand, your choice wins.
- **Drag apps** that are playing audio from one channel to another (or back to "Unassigned"). Mixer remembers each app's channel by its executable.
- **Level meters** per channel, for the Master and for the microphone (only while the window is visible).
- **Icon always visible** next to the clock instead of inside the tray arrow. Mixer turns it on once; change it in Settings > General or from Windows.
- **Tray icon** that shows the microphone: a green badge while another app uses it and a red crossed-out one when it is muted (with the Master muted, the icon is crossed out). Its menu has: Open Mixer, Quick mixer, Mute Master, Start with Windows, Start minimized, Settings..., Check for updates..., Reset Windows audio... and Quit.
- **Closing the window hides it** to the tray; Mixer keeps working. To exit completely: Quit in the tray menu.
- **Dark and light theme**.
- **English and Spanish**: by default, the Windows language; you can change it in Settings > General.
- **Signed updates**: when it opens, Mixer looks on GitHub for a new version and tells you (you can turn it off in Settings > About). It only downloads and installs if you accept.
- **Remembers everything** (channels, assignments, settings, window size and position) in `config.json`, with an automatic backup copy.
- Single instance: opening Mixer again shows the existing window.

## Install

1. Download `Mixer_<version>_x64-setup.exe` from [GitHub Releases](https://github.com/blazzito/mixer/releases/latest).
2. Run it. It installs for your user only and does not ask for administrator rights (only Enhance voice and Enhance sound ask, when you install them on a microphone or an output).

The installer is not code-signed, so Windows SmartScreen may show a warning. To continue: **More info → Run anyway**.

By default Mixer starts with Windows and starts minimized to the tray; both options can be changed from the tray or from Settings.

**Requirements:** 64-bit Windows 11. The window uses the Mica effect, which only exists on Windows 11.

## Privacy and security

- **No telemetry** and no accounts.
- **No network**, except for updates: when it opens (you can turn it off in Settings > About) and when you choose "Check for updates...", it reads `latest.json` from the latest GitHub release. It sends none of your data; GitHub sees your IP address, as with any visit. It only downloads the installer if you accept the update. The updater verifies the installer's signature against the public key built into the app before running it.
- **What it writes on your computer:**
  - `%APPDATA%\Mixer\` (`config.json`, its backup `config.json.bak`, and logs in `logs\`, at most 5 files of 1 MB). A file that cannot be read is set aside as `<name>.dañado` instead of being deleted. The development build uses `%APPDATA%\Mixer-dev\`.
  - The `Mixer` value in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (Start with Windows). Turning the option off also deletes its entry in `...\Explorer\StartupApproved\Run`. The uninstaller removes both.
  - The `IsPromoted` value of Mixer's entry in `HKCU\Control Panel\NotifyIconSettings` (icon always visible next to the clock): the same thing Windows Settings > Taskbar changes. It doesn't touch other apps' entries.
  - With Enhance voice or Enhance sound: each microphone's settings in `HKLM\SOFTWARE\Mixer\Voz\Micros\{microphone}` and each output's in `HKLM\SOFTWARE\Mixer\Sonido\Salidas\{output}` (its installer lets your user change them). Everything else is written only by that installer; see [Enhance voice](#enhance-voice).
- **No administrator rights, drivers or services.** The only exception is installing, updating, repairing or removing Enhance voice or Enhance sound, which asks for permission through the Windows prompt (UAC) each time. It does not install virtual audio devices.
- **Does not touch other processes:** no code injection, no reading their memory. For each app it only queries its executable path (with `PROCESS_QUERY_LIMITED_INFORMATION`) to show its name and icon.
- **Does not record audio.** The meters only read the peak level that Windows exposes. Enhance voice and Enhance sound process audio on the fly inside Windows audio, without saving it; they only hand Mixer levels and a 64-band spectrum for their meters, and only while you are looking at their panel.
- **Only the volume keys.** For the dial to move a channel, Mixer registers volume up, volume down and mute as Windows hotkeys (`RegisterHotKey`) only while a channel is marked. Windows only tells it about those three keys: Mixer never sees any other key. It lives in [`src-tauri/src/audio/volume_keys.rs`](src-tauri/src/audio/volume_keys.rs).
- **Microphone hotkey without watching your keyboard.** The hotkey you choose is registered with `RegisterHotKey`: Windows only tells Mixer about that combination. To know when you release it (in the hold modes), while it is held Mixer checks the state of that key and no other. It lives in [`src-tauri/src/audio/mic_hotkey.rs`](src-tauri/src/audio/mic_hotkey.rs).
- **Microphone opened without reading the audio.** Windows only computes a microphone's level while something has it open. So, while the Mixer window is focused, Mixer opens it without ever requesting the audio samples: it cannot hear, record or save anything. Windows then shows its "microphone in use" icon. Microphones that Windows reports as Bluetooth are not opened, because that would switch the headset to call mode.
- **Undocumented interface:** to send each app to an output device, Mixer uses `IAudioPolicyConfigFactory`, an undocumented Windows interface. This is the same approach used by other open-source tools such as EarTrumpet. All of its use is isolated in [`src-tauri/src/audio/policy.rs`](src-tauri/src/audio/policy.rs). To change the default microphone, "Listen to this device" and enable or disable devices it uses another one, `IPolicyConfig` (the one behind the Windows Sound control panel), isolated in [`src-tauri/src/audio/device_policy.rs`](src-tauri/src/audio/device_policy.rs).
- The app's web UI has no access to files, shell, network or opening links: only to Mixer's own commands ([`capabilities/default.json`](src-tauri/capabilities/default.json)).

## How it works

Windows remembers, for each app, which output device it should play on and at what volume. Mixer does not process audio: when an app is in a channel, Mixer sets the channel's device as the app's output and sets its audio session volume to the channel's volume (0 if it is muted). The Master is the Windows volume of the default output, which Windows applies on top. When an app goes back to "Sin asignar", it returns to the default device at 100%.

If something ends up in a strange state, **Reset Windows audio...** returns every app to the Windows default output.

## Enhance voice

Enhance voice is a Windows audio effect (an APO) made by Mixer, installed on the real microphone: what you say already comes out improved to any app, with no virtual microphone. The stages run in this order: low-cut filter, noise suppression ([nnnoiseless](https://github.com/jneem/nnnoiseless), RNNoise in Rust), gate, equalizer, de-esser, leveler, gain and a fixed limiter.

![Enhance voice panel](docs/screenshots/mejorar-voz.png)

![Enhance voice equalizer](docs/screenshots/ecualizador.png)

For Windows to load it, some system locations must be written, so **installing it on a microphone asks for administrator rights**. A separate helper does it (`mixer-voz-setup.exe`); Mixer itself still never runs as administrator. The helper only touches:

- `%ProgramFiles%\Mixer\Voz\`: the effect's DLL, in a folder only administrators can change.
- The effect's registration in `HKLM\SOFTWARE\Classes` (its CLSID and `AudioEngine\AudioProcessingObjects`).
- A few effect values of the chosen microphone (`FxProperties`), backing up what was there in `HKLM\SOFTWARE\Mixer\Voz\Respaldo`. If Windows will not load the effect otherwise, it also removes the chosen Windows enhancement (such as Voice Clarity) or turns audio enhancements on if they were off; Mixer warns you first.
- `HKLM\SOFTWARE\Mixer\Voz\Micros`: each microphone's settings.

It then restarts the Windows audio service (sound cuts out for a few seconds). Mixer checks the helper's SHA-256 fingerprint before running it.

**Removing it** (in the panel, "Remove from this microphone") leaves the microphone exactly as it was, from the backup. **Uninstalling Mixer** also removes it from every microphone, with the same permission prompt.

Limits: no echo cancellation, it does not apply to apps that open the microphone in exclusive or raw mode, and it is the same effect for every app.

## Enhance sound

The same as Enhance voice, but on an output: a Windows audio effect made by Mixer that processes everything playing through those headphones or speakers, already mixed. The stages run in this order: equalizer, volume leveling, volume boost (up to 300%) and a final limiter, which with ear protection uses the ceiling you choose. With everything off, the sound comes out exactly as it went in.

![Enhance sound panel](docs/screenshots/mejorar-sonido.png)

![Enhance sound equalizer, with what is playing now](docs/screenshots/ecualizador-sonido.png)

It is installed from **Settings > Devices**, where each microphone and output has its card:

![Settings, Devices section](docs/screenshots/dispositivos.png)

It uses the same helper and the same administrator prompt as Enhance voice. It goes into the output's "endpoint effect" slot, which is usually free: it does not touch the manufacturer's effects or Windows enhancements (if another program already uses that slot, nothing is changed). The helper backs up what it changes in `HKLM\SOFTWARE\Mixer\Sonido\Respaldo`, and each output's settings live in `HKLM\SOFTWARE\Mixer\Sonido\Salidas`. **Removing it** leaves the output as it was, and **uninstalling Mixer** removes it too.

Limits: it is per output, not per app (everything playing through that output goes through the same effect), and games that use the output in exclusive mode play without it.

## Update, repair and copy settings

- **Repair**: if Windows or a driver removes Enhance voice or Enhance sound from a device, or registers it again with another code, Mixer tells you and puts them back with the same settings.
- **Update**: if a new version of Mixer brings a new effect, the same notice offers to update the installed one. If Windows doesn't load the new one, the previous one comes back.
- Everything is done with a single administrator permission. You can dismiss the notice; while it's needed, it stays in **Settings > Devices**.
- **Copy settings from…**, in both panels, brings the settings of another microphone or output that has the effect. It can be undone.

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

cd ..\voz             # the same in voz
cargo clippy --all-targets -- -D warnings
cargo test
cargo audit
cargo deny check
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
