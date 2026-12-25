# Developing ShadowCut

**English** · [Türkçe](development.tr.md) · [Back to the README](../README.md)

## Setup

1. [Rust](https://rustup.rs) 1.100 or later, with the C++ build tools of Visual Studio.
2. [LLVM](https://github.com/llvm/llvm-project/releases), whose `libclang.dll` reads the headers of FFmpeg. Set `LIBCLANG_PATH` to its `bin` folder.
3. FFmpeg. This downloads the LGPL build that ShadowCut uses into `third_party`, checks it and prepares it, so that the window only loads it with the editor:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\get-ffmpeg.ps1
```

## Build and test

Tests and programs from `target` need FFmpeg on the `PATH`. With `SHADOWCUT_PROFILE`, they use settings, folders and a service of their own, and leave an installed ShadowCut alone:

```powershell
$env:PATH = "$PWD\third_party\ffmpeg\bin;$env:PATH"
$env:SHADOWCUT_PROFILE = 'Test'
cargo test --workspace
cargo build --release
target\release\shadowcut.exe
```

`shadowcut-probe` records and measures without a window; without arguments it lists its commands. Turn off other recorders before measuring, because they share the encoder.

This writes the installer, the portable version and their checksums to `releases/`. It needs [Inno Setup 6](https://jrsoftware.org/isinfo.php):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

## Structure

| Folder | Content |
|---|---|
| `crates/` | The program, split by responsibility |
| `locales/` | All texts, in English and Turkish; every key is in both files |
| `assets/` | The icon |
| `scripts/` | Getting FFmpeg, collecting licenses and packaging |
| `docs/` | Guide and pictures |

Dependencies between the crates only point downwards:
| Crate | Responsibility |
|---|---|
| `app` | The window: recorder, clip library, editor and settings |
| `service` | Runs in the background with the tray icon, hotkeys and the recording session |
| `probe` | Command-line harness that records and measures |
| `engine` | Wires capture, audio and media into a session with recording and replay |
| `editor` | Describes the changes to a clip, plays it with them and exports it |
| `media` | Reads, decodes, encodes and writes video and audio |
| `capture` | Delivers GPU textures of a monitor or window with timestamps |
| `audio` | Delivers PCM per application and for the microphone, and plays it |
| `input` | Hotkeys, also while a game has the focus |
| `protocol` | Messages between window and service |
| `config` | Settings and where they are stored |
| `i18n` | Texts from `locales/`, in English and Turkish |
| `platform` | Shared access to Windows, such as folders and processes |

The recording engine and the UI run as separate processes, so closing the UI
releases its memory completely. They talk over a named pipe, with one line of
JSON per request and response.

One encoder feeds both the replay buffer and the recording, so running both
costs the game no more than one.

The set of tracks is fixed when a recording starts, because MP4 cannot gain a
track midway. Apps that open later go to the track their rule names, or to
"system and other".

Instant replay uses a ring buffer in a temporary file on disk by default. A RAM
buffer is an option.

Recordings are written as a fragmented MP4, which stays playable after a crash.
At the end they become a regular MP4 without copying the media: ShadowCut adds
the index itself, because FFmpeg would hold about 80 MB per hour in memory.

The editor never changes a clip. Several clips are one `Footage`, in which every
picture and sound has a time of its own. The edit is a list of pieces that refer to
parts of the footage: pictures in order and without gaps, and for each sound pieces
with free places. The player and the export both follow it. Sounds that were moved
apart are read by one reader for each place in the footage. An export copies the
encoded picture when the parts come from one clip and start at a key frame, and
otherwise encodes it again. Only the clip at the current time is open. Drafts of the
older form, which had cuts instead of pieces, are converted when they are opened.
The window loads FFmpeg and the graphics libraries only when the editor opens.

Colors, sizes and fonts are in `crates/app/ui/theme.slint`.

## Releasing

Set the version in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, add a section at the top of `CHANGELOG.md`, and push a tag such as `v1.1.0`. GitHub Actions tests, builds and publishes the packages with that section as the release notes. The program finds updates by the name of the repository and of these files, so neither may change.
