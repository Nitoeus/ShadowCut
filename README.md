<div align="center">
  <img src="assets/icon.png" alt="" width="96" height="96" />
  <h1>ShadowCut</h1>
  <p><strong>Screen recorder with instant replay and a clip editor, for Windows 11.</strong></p>
  <p>Save what just happened with one key, with every app's sound on its own track,<br />and cut it in the same program.</p>
  <p>
    <a href="https://github.com/Nitoeus/ShadowCut/releases/latest"><strong>Download</strong></a> ·
    <a href="docs/guide.md">Guide</a> ·
    <a href="CHANGELOG.md">Changelog</a> ·
    <a href="LICENSE">GPL-3.0</a>
  </p>
  <p><strong>English</strong> · <a href="README.tr.md">Türkçe</a></p>
</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-en-dark.png" />
    <img src="docs/images/hero-en-light.png" alt="The clips of ShadowCut next to the list of games" width="1000" />
  </picture>
</p>

> **Needs an NVIDIA graphics card** (with NVENC) and Windows 11. Other graphics cards are not supported.

## What it does

### Records and replays

Press a key to record, or let instant replay keep the last moments ready and save them after they happened. Up to 240 FPS in H.264 or HEVC, encoded by the graphics card. Pick one of four qualities and see how much room a minute needs, or set every value yourself.

A small service does the work, so the window can stay closed while you play. A message in the corner tells what was saved; it is not part of the video.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/record-en-dark.png" />
    <img src="docs/images/record-en-light.png" alt="The recording page with the newest clip" width="900" />
  </picture>
</p>

### Every sound on its own track

The game, your microphone, Discord or any other app and the rest of the system are recorded separately, each with its own switch. Mute your friends later without losing the game. The first track has everything together, so every player and website plays all of it.

Choose which microphone is recorded. It is open always, with a key, or only while a key is held.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/sound-en-dark.png" />
    <img src="docs/images/sound-en-light.png" alt="The sound tracks in the settings" width="900" />
  </picture>
</p>

### Clips in order

Every game has a folder of its own with its picture. Search, sort, star favourites, drag clips to other folders or straight into a chat, and see at once what is a replay, a recording or a cut.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/clips-en-dark.png" />
    <img src="docs/images/clips-en-light.png" alt="The clips of one game" width="900" />
  </picture>
</p>

### An editor for clips

Split, move, shorten and join pieces of the picture and of every sound. Zoom in on a moment, change colors, fade, add music, and export without loss, below 10 MB for Discord, or only the sound. The original never changes, and drafts are kept.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/editor-en-dark.png" />
    <img src="docs/images/editor-en-light.png" alt="The editor with picture, sounds and properties" width="900" />
  </picture>
</p>

Everything is described in the **[guide](docs/guide.md)**.

## Download

Needs Windows 11 (64-bit) and an NVIDIA graphics card. Get one of these from the [latest release](https://github.com/Nitoeus/ShadowCut/releases/latest):

| File | |
| --- | --- |
| `ShadowCut-*-Setup.exe` | Installer, no administrator rights |
| `ShadowCut-*-Portable.zip` | Portable, nothing to install |

The files are not signed, so Windows SmartScreen may warn you. To check a download, compare it with `SHA256SUMS.txt` from the same release:

```powershell
Get-FileHash .\ShadowCut-*-Setup.exe
```

## Getting started

Open ShadowCut and turn on **Instant replay** if you want it. Then close the window and play:

| Key | |
| --- | --- |
| <kbd>Alt</kbd> + <kbd>F7</kbd> | Start or stop recording |
| <kbd>Alt</kbd> + <kbd>F8</kbd> | Save the instant replay |
| <kbd>Alt</kbd> + <kbd>F6</kbd> | Mark this moment of the recording |
| <kbd>Right Ctrl</kbd> | Hold to talk |

All keys can be changed in Settings, **Hotkeys**. Clips are saved in the `ShadowCut` folder of your videos. To quit completely, right-click the icon next to the clock.

## Updates

ShadowCut looks for a newer version on GitHub when its window opens and once a day while it is open, and only tells you about it. Nothing is downloaded until you press **Update**; the installer is then checked against its SHA-256 sum before it runs. The portable version opens the download page instead.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/update-en-dark.png" />
    <img src="docs/images/update-en-light.png" alt="A newer version on the page About" width="640" />
  </picture>
</p>

## Security and privacy

- No account, no tracking. Your videos never leave your computer.
- ShadowCut goes online for two things: to look for updates on GitHub, and to ask the shops of Steam and Microsoft for the picture of a game that has none on your computer. Only the name of the game or its number there is sent. Settings, **Look** turns the pictures off.
- Nothing is injected into games. Windows itself delivers the picture and the sound.
- Only the state of the hotkeys you chose is read. What you type is not recorded.
- Instant replay keeps the last moments in a temporary file on your computer.
- Settings and drafts stay in `%APPDATA%\ShadowCut`. They are **not encrypted**.

## Building

Needs [Rust](https://rustup.rs) with the MSVC build tools, LLVM and [Inno Setup 6](https://jrsoftware.org/isinfo.php). The steps are in [Developing ShadowCut](docs/development.md).

## License

[GNU GPL v3.0](LICENSE) — © 2026 Nitoeus.

ShadowCut uses [FFmpeg](https://ffmpeg.org) under the LGPL and [Slint](https://slint.dev) under the GPL. The licenses of all parts are in the `licenses` folder of each download.
