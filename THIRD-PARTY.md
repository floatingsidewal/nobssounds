# Third-party code

NoBSSounds is MIT (see [LICENSE](LICENSE)). The exe statically links these, all
built from source by Cargo:

| Component | Used for | Licence |
|---|---|---|
| [LAME](https://lame.sourceforge.io/) (via `mp3lame-sys`) | MP3 export | LGPL-2.0 |
| [libvorbis / libogg](https://xiph.org/) (via `vorbis_rs`) | OGG export | BSD-3-Clause |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | Decoding | MPL-2.0 |
| [flacenc](https://github.com/yotarok/flacenc-rs) | FLAC export | Apache-2.0 |
| [rodio](https://github.com/RustAudio/rodio) / [cpal](https://github.com/RustAudio/cpal) | Audio output | MIT / Apache-2.0 |
| [egui / eframe](https://github.com/emilk/egui) | The window | MIT / Apache-2.0 |
| [rubato](https://github.com/HEnquist/rubato) | Resampling for M4A | MIT |

LAME is LGPL. All of NoBSSounds' source is in this repository, so you can rebuild
the exe against a modified LAME (`cargo build --release` after patching
`mp3lame-sys`), which is what the LGPL asks for. The Symphonia sources are
unmodified. AAC encoding and the WMA, AMR, AC-3 and Opus decoders are Windows'
own (Media Foundation) and are not shipped with NoBSSounds.

The No BS brand art in `assets/brand/` is part of this project (MIT).
