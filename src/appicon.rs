//! The No BS mark for NoBSSounds (see assets/brand/BRAND.md), embedded in the exe.

/// Multi-size .ico, written next to the installed exe for file associations.
pub const ICO: &[u8] = include_bytes!("../assets/nbs.ico");
const PNG_64: &[u8] = include_bytes!("../assets/nbs-64.png");
const PNG_256: &[u8] = include_bytes!("../assets/nbs-256.png");

/// RGBA pixels of the mark: 64 px (window icon) or 256 px (empty screen).
pub fn rgba(big: bool) -> (Vec<u8>, u32, u32) {
    let mut d = png::Decoder::new(std::io::Cursor::new(if big { PNG_256 } else { PNG_64 }));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let Ok(mut r) = d.read_info() else { return (vec![0; 4], 1, 1) };
    let mut buf = vec![0; r.output_buffer_size().unwrap_or(0)];
    let Ok(info) = r.next_frame(&mut buf) else { return (vec![0; 4], 1, 1) };
    buf.truncate(info.buffer_size());
    (buf, info.width, info.height)
}
