![NoBSSounds](assets/brand/nobs-sounds-banner.png)

# NoBSSounds

**Double-click a sound. It plays. That's it.**

I hate bloatware. I hate media players that want an account, push a "library",
run a background service, phone home, ask me to rate them, or stutter and hang
while they "organize" my music before playing one file. Windows is full of
them, and so is every other platform.

So I made my own. NoBSSounds is built for me, for my own use, and it does only
what I need. If you want the same thing, you're welcome to it.

## What it does

- **Plays almost anything**: MP3, WAV, FLAC, OGG, Opus, M4A/AAC, ALAC, AIFF,
  CAF, MKA, WMA, AMR, AC-3 and more, in one small window.
- **Opens straight into playback.** No home screen, no library, no splash.
- **Doesn't glitch.** Decoding runs ahead of the speakers in its own thread, and
  if you plug in headphones mid-song, playback follows the new default device.
- **One-click export**: MP3, M4A, WAV, FLAC or OGG. The copy goes next to the
  original. The only question it ever asks is whether to overwrite a file that
  is already there.
- **PowerToys Peek**: select a file in Explorer and press Space (or Ctrl+Space).
  Peek plays MP3, WAV, FLAC, OGG, M4A, AAC, WMA and AMR itself, and NoBSSounds
  fills in a preview for the rest (AIFF, Opus, CAF, MKA, AC-3 and others): a
  play button and a waveform you can click. The Explorer preview pane gets the
  same preview.
- **One window.** Open another file and it plays in the window you already have.

That's the whole list.

## What it doesn't do

No accounts. No ads. No telemetry. No updater running in the background. No
media library. No tray icon. No startup entry. It doesn't change your settings
until you ask it to.

## Screenshots

![Playing a FLAC file](docs/screenshots/player.png)

![An export just finished](docs/screenshots/export.png)

![The one question it asks](docs/screenshots/overwrite.png)

![Nothing open yet](docs/screenshots/empty.png)

The preview in PowerToys Peek and the Explorer preview pane:

![Peek preview of an AIFF file](docs/screenshots/peek.png)

## Install

**Windows**: download `nbs-<version>-windows-x64.exe` (Intel and AMD PCs) or
`nbs-<version>-windows-arm64.exe` (ARM PCs, such as Snapdragon laptops) from
[Releases](https://github.com/floatingsidewal/nobssounds/releases) and run it
from anywhere. It's one file. It isn't code-signed yet, so the first time,
SmartScreen asks: click **More info > Run anyway**. It isn't on winget.

To make it your sound player, open **••• > Register locally** in the app (or
run `nbs --register`), then click **Set default** in the Settings page that
opens. Windows doesn't let apps make themselves the default, which is fine by
me. Registering copies the exe to `%LOCALAPPDATA%\Programs\NoBSSounds`, and
adds the Peek and preview-pane preview and a **Convert with NoBSSounds** menu in
Explorer (on Windows 11 it's under *Show more options*). **Unregister** undoes
all of it.

## Exports

| Button | What you get |
|---|---|
| MP3 | LAME VBR V0 (about 245 kbps), gapless |
| M4A | AAC, 192 kbps (Windows' own encoder) |
| WAV | Uncompressed, 16 or 24 bit to match the source |
| FLAC | Lossless, 16 or 24 bit to match the source |
| OGG | Vorbis, quality 6 (about 192 kbps) |

Title, artist and album tags are carried over to MP3 and OGG.

## Keys

| Key | Does |
|---|---|
| Space, click the button | Play / pause |
| ← / → | Back / forward 5 s (Shift: 30 s) |
| Click or drag the waveform | Jump |
| Home | Back to the start |
| ↑ / ↓ | Volume |
| L | Loop |
| Page Up / Page Down | Previous / next sound in the folder |
| Ctrl+O | Open |

## Command line

```
nbs song.flac                                  play
nbs --convert mp3|m4a|wav|flac|ogg <files or folders>
nbs --register | --unregister
```

From the command line, `--convert` never overwrites: if the name is taken you
get `song (1).mp3`.

## Build

Needs Rust (MSVC toolchain) and the VS 2022 C++ Build Tools.

```
pwsh ./build.ps1               # dist\nbs-x64.exe or dist\nbs-arm64.exe, for this PC
pwsh ./build.ps1 -Arch arm64   # cross-build for ARM64 (needs the VS ARM64 build tools)
cargo test --release           # round-trips every export format
```

Releases are built by GitHub Actions; see [RELEASING.md](RELEASING.md).

## Known gaps

- Windows only for now (x64 and ARM64). The player and converter are plain
  Rust and should port, but only Windows is built and tested.
- WMA, AMR, AC-3 and Opus play through Windows' own codecs, so they depend on
  what your Windows has installed.
- The exe isn't code-signed yet.

## Licence

My code is MIT. The MP3 encoder is LAME, which is LGPL; details are in
[THIRD-PARTY.md](THIRD-PARTY.md).

Part of the No BS family, with
[NoBSPhotos](https://github.com/floatingsidewal/nobsphotos) and
[NoBSVideo](https://github.com/floatingsidewal/nobsvideo).
