# What's new in Mixer

Each section is a version, in English (the Spanish one is in CHANGELOG.md).
Mixer shows the new version's section in its language when it opens after
an update, and `scripts/release.ps1` publishes both as the release notes.
Versions before 0.7.0 only have Spanish notes.

## 0.9.1

- When it opens, Mixer tells you if there's a new version. It only looks
  on GitHub; nothing is downloaded without your permission. Turn it off
  in Settings > About.
- Each channel's app list is shorter: first the apps that are playing,
  then the open ones, and the rest under "Off", which opens with a click.
- Fixed: with Enhance voice on a stereo microphone, WhatsApp (and other
  calling apps) said the microphone was unavailable. When you open Mixer,
  accept the notice to update the effects.

## 0.9.0

- Device priority: sort each channel's outputs (and the microphones) by
  dragging the bars in the list. The first connected one plays; if it's
  disconnected, the next one takes over, and it goes back when you
  reconnect it. Clicking a device puts it first.
- If Windows registers your headphones or microphone again with another
  code (after an update or on another USB port), Mixer recognizes them
  and keeps their channels and their place in the list.
- On-screen notice when a device is connected or disconnected, saying
  where the sound goes. Turn it off in Settings > Notices.
- Repair the effects: if Windows removes Enhance voice or Enhance sound
  from a device, Mixer tells you and puts them back with the same
  settings. The same goes for updating them when there's a new version,
  all with a single administrator permission.
- Copy settings from… in Enhance voice and Enhance sound, to use another
  device's settings.
- Mixer's icon always stays visible next to the clock. Change it in
  Settings > General.
- Fixed: choosing a disconnected device for a channel gave an error.

## 0.8.0

- Mixer in English: choose the language in Settings > General
  (Automatic uses the Windows one, Español or English). It applies right
  away in every window and in the tray menu.
- From this version on, what's new in each version also comes in English.

## 0.7.1

- The Enhance sound equalizer names its bands with music words:
  sub-bass, bass, body, mids, definition, presence, sparkle and air,
  depending on their frequency.

## 0.7.0

- Enhance sound: a Mixer effect on an output (headphones, speakers) for
  everything that plays through it. A large equalizer with listening
  presets (more bass, clear voices, footsteps in games, music, movies,
  night…), Level volume (night mode), Boost volume up to 300% for what
  plays too quietly, and Ear protection with the ceiling you choose. A
  final limiter keeps it from distorting. With meters and the spectrum of
  what's playing. It's installed from Settings > Devices and asks for
  administrator permission once per output.
- New Settings: bigger and in sections (General, Microphone, Notices,
  Devices and About). In Devices, each microphone and output with its
  Enhance voice or Enhance sound, and the disabled and disconnected ones
  together in a section that expands. In About you can see what's new
  again.
- When installing Enhance voice, Mixer no longer reports as failed an
  installation that did work while something was playing.
