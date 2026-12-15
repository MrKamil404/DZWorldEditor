//! Reads the normal maps the engine keeps as `.edds` (`Graphics\Textures\Water\*_no.edds`).
//!
//! The file starts with a plain DDS header, with the DX10 part when its FourCC says so. A table
//! follows with one entry per mipmap, the smallest first: `COPY` or `LZ4 ` and the size of its
//! data. Then comes the data in the same order, so the full size picture is last. Only `COPY`
//! with BC5 (two channels, DXGI 82 to 84) is read here, which is what the water uses.
use crate::paa::Texture;
use anyhow::{bail, ensure, Context, Result};

/// The full size picture: x and y of the normal in red and green, blue and alpha full.
pub fn normal_map(b: &[u8]) -> Result<Texture> {
    ensure!(b.len() > 148 && b.starts_with(b"DDS "), "Not a DDS file");
    let word = |at: usize| -> Result<u32> { Ok(u32::from_le_bytes(b.get(at..at + 4).context("The file is cut short")?.try_into()?)) };
    let (height, width, mips) = (word(12)?, word(16)?, word(28)?.max(1) as usize);
    ensure!((4..=8192).contains(&width) && (4..=8192).contains(&height) && mips <= 14, "Odd size");
    ensure!(&b[84..88] == b"DX10" && (82..=84).contains(&word(128)?), "Not a two channel normal map");
    let table = 148;
    let mut at = table + mips * 8;
    for i in 0..mips - 1 {
        at += word(table + i * 8 + 4)? as usize;
    }
    let last = table + (mips - 1) * 8;
    if b.get(last..last + 4) != Some(b"COPY") {
        bail!("The picture is compressed");
    }
    let (bw, bh) = (width.div_ceil(4) as usize, height.div_ceil(4) as usize);
    let data = b.get(at..at + bw * bh * 16).context("The file is cut short")?;
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![255u8; w * h * 4];
    for (k, block) in data.chunks_exact(16).enumerate() {
        let (x0, y0) = (k % bw * 4, k / bw * 4);
        for c in 0..2 {
            let values = channel(block[c * 8..c * 8 + 8].try_into().unwrap());
            for (i, v) in values.iter().enumerate() {
                let (x, y) = (x0 + i % 4, y0 + i / 4);
                if x < w && y < h {
                    rgba[(y * w + x) * 4 + c] = *v;
                }
            }
        }
    }
    Ok(Texture { width, height, rgba })
}

/// The 16 values of a BC4 block.
fn channel(b: [u8; 8]) -> [u8; 16] {
    let (p, q) = (b[0] as u32, b[1] as u32);
    let mut steps = [p, q, 0, 0, 0, 0, 0, 255];
    if p > q {
        for i in 1..7 {
            steps[i + 1] = ((7 - i as u32) * p + i as u32 * q) / 7;
        }
    } else {
        for i in 1..5 {
            steps[i + 1] = ((5 - i as u32) * p + i as u32 * q) / 5;
        }
    }
    let bits = u64::from_le_bytes(b) >> 16;
    std::array::from_fn(|i| steps[(bits >> (3 * i) & 7) as usize] as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_full_size_picture_is_the_last_one() {
        let mut b = vec![0u8; 148];
        b[..4].copy_from_slice(b"DDS ");
        b[12] = 8;
        b[16] = 8;
        b[28] = 2;
        b[84..88].copy_from_slice(b"DX10");
        b[128] = 83;
        for size in [16u32, 64] {
            b.extend(b"COPY");
            b.extend(size.to_le_bytes());
        }
        b.extend([9u8; 16]);
        // All 200 in red; in green the steps from 255 to 0.
        let block = [200, 200, 0, 0, 0, 0, 0, 0, 255, 0, 0b1000_1000, 0b1100_0110, 0b1111_1010, 0, 0, 0];
        for _ in 0..4 {
            b.extend(block);
        }
        let t = normal_map(&b).unwrap();
        assert_eq!((t.width, t.height), (8, 8));
        assert_eq!(&t.rgba[..4], &[200, 255, 255, 255]);
        assert_eq!(t.rgba[5], 0, "the second step is the other end");
        assert!(normal_map(&b[..200]).is_err() && normal_map(b"DDS ").is_err());
        b[156..160].copy_from_slice(b"LZ4 ");
        assert!(normal_map(&b).is_err());
    }
}
