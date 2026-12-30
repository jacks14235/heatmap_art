//! Uncompressed TIFF encoder for print-ready downloads.

/// Encode an 8-bit RGB or RGBA image as little-endian TIFF with no compression.
pub fn encode_tiff_raw(pixels: &[u8], width: u32, height: u32, alpha: bool) -> Result<Vec<u8>, String> {
    let samples = if alpha { 4u32 } else { 3u32 };
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(samples as usize))
        .ok_or_else(|| "tiff dimensions overflow".to_string())?;
    if pixels.len() != expected {
        return Err(format!(
            "tiff pixel length {} does not match {}×{}×{}",
            pixels.len(),
            width,
            height,
            samples
        ));
    }

    let strip_offset = 8u32;
    let strip_bytes = expected as u32;

    // BitsPerSample lives right after the strip (and optional pad to even).
    let mut cursor = strip_offset as usize + expected;
    if cursor % 2 == 1 {
        cursor += 1;
    }
    let bps_offset = cursor as u32;
    cursor += (samples as usize) * 2;
    if cursor % 2 == 1 {
        cursor += 1;
    }
    let ifd_offset = cursor as u32;

    // IFD entries must be sorted by tag. SHORT values with count=1 are stored
    // in the low bytes of the 4-byte value/offset field.
    let mut entries: Vec<(u16, u16, u32, u32)> = vec![
        (256, 4, 1, width),            // ImageWidth
        (257, 4, 1, height),           // ImageLength
        (258, 3, samples, bps_offset), // BitsPerSample
        (259, 3, 1, 1),                // Compression = none
        (262, 3, 1, 2),                // PhotometricInterpretation = RGB
        (273, 4, 1, strip_offset),     // StripOffsets
        (277, 3, 1, samples),          // SamplesPerPixel
        (278, 4, 1, height),           // RowsPerStrip
        (279, 4, 1, strip_bytes),      // StripByteCounts
        (284, 3, 1, 1),                // PlanarConfiguration = chunky
    ];
    if alpha {
        // ExtraSamples = unassociated alpha
        entries.push((338, 3, 1, 2));
    }
    entries.sort_by_key(|e| e.0);

    let ifd_size = 2 + entries.len() * 12 + 4;
    let mut buf = Vec::with_capacity(ifd_offset as usize + ifd_size);

    // Header: II + magic 42 + IFD offset
    buf.extend_from_slice(&[0x49, 0x49, 0x2A, 0x00]);
    buf.extend_from_slice(&ifd_offset.to_le_bytes());
    debug_assert_eq!(buf.len(), 8);

    buf.extend_from_slice(pixels);
    while buf.len() < bps_offset as usize {
        buf.push(0);
    }
    for _ in 0..samples {
        buf.extend_from_slice(&8u16.to_le_bytes());
    }
    while buf.len() < ifd_offset as usize {
        buf.push(0);
    }

    let n = entries.len() as u16;
    buf.extend_from_slice(&n.to_le_bytes());
    for (tag, typ, count, value) in entries {
        buf.extend_from_slice(&tag.to_le_bytes());
        buf.extend_from_slice(&typ.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        buf.extend_from_slice(&value.to_le_bytes());
    }
    buf.extend_from_slice(&0u32.to_le_bytes()); // no next IFD

    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_rgb_header() {
        let pixels = vec![255u8, 0, 0, 0, 255, 0, 0, 0, 255, 128, 128, 128];
        let tiff = encode_tiff_raw(&pixels, 2, 2, false).unwrap();
        assert_eq!(&tiff[0..4], &[0x49, 0x49, 0x2A, 0x00]);
        assert_eq!(&tiff[8..12], &pixels[0..4]);
        assert!(tiff.len() > 8 + pixels.len());
    }

    #[test]
    fn encodes_rgba() {
        let pixels = vec![1u8, 2, 3, 255];
        let tiff = encode_tiff_raw(&pixels, 1, 1, true).unwrap();
        assert_eq!(&tiff[0..4], &[0x49, 0x49, 0x2A, 0x00]);
        assert_eq!(&tiff[8..12], &[1, 2, 3, 255]);
    }
}
