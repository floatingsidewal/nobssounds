![NoBSSounds](assets/brand/nobs-sounds-banner.png)

# NoBSSounds

**Double-click a sound. It plays. That's it.**

One small window: what's playing, its waveform, a play button, and five buttons that save
it as something else. NoBSSounds is a free, open source sound player and converter for
Windows. It has no idea what else is on your disk, and it doesn't want to know.

**[Download NoBSSounds for Windows](https://github.com/floatingsidewal/nobssounds/releases/latest)**

It's one file, with nothing to install. Take the `x64` one for Intel and AMD PCs, or
`arm64` for ARM PCs such as Snapdragon laptops. It isn't code-signed yet, so the first
time, SmartScreen asks: click **More info > Run anyway**.
[More about installing](#install).

Like it? [Buy me a coffee](https://buymeacoffee.com/floatingsidewalk). The app
will never ask you to.

## See it

![Playing a FLAC file, with its waveform and the five export buttons](docs/screenshots/player.png)

*This is all of it. The window really is that small.*

| | |
|---|---|
| ![An export just finished: Saved ticks.flac](docs/screenshots/export.png) | ![ticks.flac already exists. Overwrite, Keep both or Cancel](docs/screenshots/overwrite.png) |
| *One click, saved* | *The one question it asks* |
| ![Nothing open yet: drop a sound file here](docs/screenshots/empty.png) | ![The preview in PowerToys Peek, with a play button and a waveform](docs/screenshots/peek.png) |
| *Nothing open yet* | *The preview in PowerToys Peek* |

## What it does

### Listen

- **Plays almost anything**: MP3, WAV, FLAC, OGG, M4A, AAC, ALAC, AIFF and CAF on its
  own, and Opus, WMA, AMR and AC-3 with the codecs in Windows.
- **Shows you the sound.** The waveform isn't decoration: see where the quiet part ends
  and click there.
- **Keeps up with your headphones.** Plug them in halfway through and the sound moves over
  to them.
- **Loops**, and remembers that you like it that way, along with the volume.
- **Steps through the folder** with Page Up and Page Down.
- **One window.** Open another sound and it plays in the window you already have.
- **Tells you what you've got**: title, artist, codec, sample rate, channels, bit depth and
  size, in one line.

### Convert

Each button has one good setting, so there's nothing to choose. The copy goes next to the
original.

| Button | What you get |
|---|---|
| MP3 | Variable bit rate, about 245 kbps (LAME V0) |
| M4A | AAC, 192 kbps |
| WAV | Uncompressed, 16 or 24 bit to match the source |
| FLAC | Lossless, 16 or 24 bit to match the source |
| OGG | Vorbis, quality 6, about 192 kbps |

- **Keep listening** while it converts. You can start several formats at once.
- **It asks before it replaces a file**: overwrite, keep both or cancel. That's the only
  question in the app.
- **No half-finished files.** The copy gets its name when it's complete, not before.
- **Whole folders**, from Explorer's right-click menu or [the command line](#command-line).

### Peek

These arrive when you [register](#install) the app:

- **More previews in PowerToys Peek.** Peek already plays the common formats. NoBSSounds
  fills in others, such as AIFF, Opus, CAF and MKA: a play button, and a waveform you can
  click. It starts playing right away.
- **The same preview in Explorer's preview pane**, for every format it opens.
- **A "Convert with NoBSSounds" menu** in Explorer, for sound files and folders.

That's the whole list.

### What it doesn't do

No accounts. No ads. No upsells. No telemetry. No library, and nothing that scans your disk
to build one. No store. No equalizer with a paid version. No updater running in the
background. No tray icon. No startup entry. It doesn't change your PC until you ask it to.

## Why I built it

Somebody sends you a recording. You want to hear it. That's about as small as a task gets.

And yet I kept meeting players that wanted an account first, or pushed a "library", ran a
background service, phoned home, asked me to rate them, or stuttered and hung while they
"organized" my music before playing one file. All that, for a nine-second voice note.

A sound file needs a play button. Sometimes it needs to be an MP3 instead, and that's one
more button, not a subscription and not a website.

So I made my own. NoBSSounds is built for me, for my own use, and it does only what I
need. If you want the same thing, you're welcome to it.

## Make it yours

It's open, so open it up. My code is [MIT licensed](LICENSE): fork it, recolour it, wire it
into something else, or throw out the player and keep the converter. No need to ask, just
keep the licence notice.

This is a small one, a good size for a first project of your own, with or without an AI
beside you. `cargo test` converts a sound to each format and back, so you'll hear about
it quickly if you break something. Want a sixth button? Start in
[src/export.rs](src/export.rs).

One part isn't mine to give away on those terms. The MP3 encoder is LAME, and it's LGPL:
if you pass on a build, the people who get it must be able to swap in their own version of
LAME. Keeping your source open, as it is here, takes care of that.
[THIRD-PARTY.md](THIRD-PARTY.md) has that and the rest of the list.

## Thanks

Thank you to [LAME](https://lame.sourceforge.io/). It has been making MP3s sound good for
longer than most apps have existed, and it's the reason the first button on the row is
worth clicking.

Thank you to [Symphonia](https://github.com/pdeljanov/Symphonia), which does most of the
decoding, to [Xiph.Org](https://xiph.org/) for Vorbis, to
[flacenc](https://github.com/yotarok/flacenc-rs),
[rodio](https://github.com/RustAudio/rodio) and
[cpal](https://github.com/RustAudio/cpal), and to [egui](https://github.com/emilk/egui) for
the window.

Then there's [PowerToys](https://github.com/microsoft/PowerToys). It's great, and Peek, the
part this app plugs into, is one of the nicest ideas in it. It comes from a long line of
people who looked at Windows, thought "this could be easier", and shared what they made.
I owe all of them.

A toolbox like that has to carry something for everyone, so it gets heavier every year. It
can't really be otherwise. What's new is that you no longer need to carry the whole box to
get the one tool. Software has become something you can make to measure: small, odd, and
exactly right for you. This one is a play button and a waveform, because that's what I
wanted. What would yours be?

## The No BS family

Same idea, same mark: each one does its job and nothing else.

- **[NoBSPhotos](https://github.com/floatingsidewal/nobsphotos)**: view, edit and
  convert photos.
- **[NoBSVideo](https://github.com/floatingsidewal/nobsvideo)**: double-click a
  video. It plays.
- **NoBSSounds**: you're here.
- **[NoBSPdf](https://github.com/floatingsidewal/nobspdf)**: read a PDF, fill it in,
  sign it, save a copy.

---

# The details

## Install

1. Get `nbs-<version>-windows-x64.exe` (Intel and AMD PCs) or
   `nbs-<version>-windows-arm64.exe` (ARM PCs) from
   [Releases](https://github.com/floatingsidewal/nobssounds/releases/latest).
   `SHA256SUMS.txt` is there too, if you like to check.
2. Run it from anywhere. The first time, SmartScreen asks, because the exe isn't
   code-signed yet: click **More info > Run anyway**.

It isn't on winget yet.

**To make it your sound player**, open **••• > Register locally** in the app (or run
`nbs --register`), then click **Set default** in the Settings page that opens. Windows
doesn't let apps make themselves the default, which is fine by me. Registering, for your
user only:

- copies the exe to `%LOCALAPPDATA%\Programs\NoBSSounds` (a previous copy is kept as
  `nbs.old.exe`);
- adds NoBSSounds to **Open with** and to Windows' list of default apps;
- adds the previews for Peek and the preview pane;
- adds the **Convert with NoBSSounds** menu in Explorer. On Windows 11 it's under *Show
  more options*.

**Unregister** takes all of that out again, except the copied exe. It stays in that folder
until you delete it.

**What it keeps on your PC:** one small text file, `%APPDATA%\NoBSSounds\settings.txt`,
with the volume and whether loop is on.

## Keys

| Key | Does |
|---|---|
| Space | Play / pause |
| ← / → | Back / forward 5 s (Shift: 30 s) |
| Click or drag the waveform | Jump |
| Home | Back to the start |
| ↑ / ↓ | Volume |
| L | Loop |
| Page Up / Page Down, Ctrl+← / Ctrl+→ | Previous / next sound in the folder |
| Ctrl+O | Open |

## Command line

```
nbs song.flac                                               play
nbs --convert mp3|m4a|wav|flac|ogg <files or folders>       save copies next to the originals
nbs --register | --unregister
```

There's nobody to ask here, so `--convert` never replaces a file: if the name is taken you
get `song (1).mp3`. The Explorer menu works the same way. A folder means the sounds directly
in it, and files already in that format are skipped.

## Known gaps

- Windows only for now (x64 and ARM64). The player and converter are mostly plain Rust and
  should port, but only Windows is built and tested.
- WMA, AMR, AC-3 and Opus play through Windows' own codecs, so they depend on what your
  Windows has installed. M4A export uses Windows' encoder too.
- Title, artist and album are carried over to MP3 and OGG only. Cover art and other tags
  aren't copied.
- MP3 is stereo at most. Surround sound is mixed down.
- An export can't be cancelled, other than by closing the app.
- The exe isn't code-signed yet.

## Build

Needs Rust (MSVC toolchain) and the VS 2022 C++ Build Tools.

```
pwsh ./build.ps1               # dist\nbs-x64.exe or dist\nbs-arm64.exe, for this PC
pwsh ./build.ps1 -Arch arm64   # cross-build for ARM64 (needs the VS ARM64 build tools)
cargo test --release           # round-trips every export format
```

Releases are built by GitHub Actions; see [RELEASING.md](RELEASING.md).

## Licence

My code is [MIT](LICENSE). The MP3 encoder is LAME, which is LGPL; that and the other
parts are in [THIRD-PARTY.md](THIRD-PARTY.md).
