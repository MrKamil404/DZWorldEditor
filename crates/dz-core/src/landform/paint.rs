//! The uplift map painted by hand: where the ground rises, 0 to 255 on a square grid over the
//! whole map. It is kept in the project as deflated bytes written as hex, so a map of 512 by
//! 512 that is mostly empty takes a few kilobytes.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::io::{Read, Write};

#[derive(Clone, Debug, PartialEq)]
pub struct UpliftPaint {
    /// Cells a side.
    pub side: usize,
    /// Row 0 on the south edge of the map, as the heightmap.
    pub data: Vec<u8>,
}

impl UpliftPaint {
    pub const SIDE: usize = 512;

    pub fn new(side: usize) -> Self {
        let side = side.clamp(16, 4096);
        Self { side, data: vec![0; side * side] }
    }

    /// The uplift at `(u, v)`, both 0 to 1 across the map, from 0 to 1.
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        let n = self.side;
        let (x, y) = ((u * n as f32 - 0.5).clamp(0.0, (n - 1) as f32), (v * n as f32 - 0.5).clamp(0.0, (n - 1) as f32));
        let (i, j) = (x as usize, y as usize);
        let (a, b) = (x - i as f32, y - j as f32);
        let (i1, j1) = ((i + 1).min(n - 1), (j + 1).min(n - 1));
        let at = |i: usize, j: usize| self.data[j * n + i] as f32 / 255.0;
        at(i, j) * (1.0 - a) * (1.0 - b) + at(i1, j) * a * (1.0 - b) + at(i, j1) * (1.0 - a) * b + at(i1, j1) * a * b
    }

    /// Paints a soft round dab at `(u, v)` (0 to 1 across the map) of `radius` (also across the
    /// map): towards `value` (0 to 1) by `strength` (0 to 1) in the middle, less towards its
    /// edge, as `falloff` (0 hard, 1 soft) says. Gives whether anything changed.
    pub fn dab(&mut self, u: f32, v: f32, radius: f32, value: f32, strength: f32, falloff: f32) -> bool {
        let n = self.side as f32;
        let r = (radius * n).max(0.5);
        let (cx, cy) = (u * n - 0.5, v * n - 0.5);
        let (x0, x1) = (((cx - r).floor().max(0.0)) as usize, ((cx + r).ceil().min(n - 1.0)).max(0.0) as usize);
        let (y0, y1) = (((cy - r).floor().max(0.0)) as usize, ((cy + r).ceil().min(n - 1.0)).max(0.0) as usize);
        let target = (value.clamp(0.0, 1.0) * 255.0).round();
        let mut changed = false;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 - cx).hypot(y as f32 - cy)) / r;
                if d > 1.0 {
                    continue;
                }
                let soft = falloff.clamp(0.0, 1.0);
                let w = if d <= 1.0 - soft { 1.0 } else { let t = (1.0 - d) / soft.max(1e-3); t * t * (3.0 - 2.0 * t) };
                let k = y * self.side + x;
                let old = self.data[k] as f32;
                let new = (old + (target - old) * (w * strength.clamp(0.0, 1.0))).round().clamp(0.0, 255.0) as u8;
                if new != self.data[k] {
                    self.data[k] = new;
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|v| *v == 0)
    }

    fn to_text(&self) -> String {
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        let _ = z.write_all(&self.data);
        let bytes = z.finish().unwrap_or_default();
        let mut s = format!("{}:", self.side);
        for b in bytes {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    fn from_text(s: &str) -> Option<Self> {
        let (side, hex) = s.split_once(':')?;
        let side: usize = side.parse().ok()?;
        if !(16..=4096).contains(&side) || hex.len() % 2 != 0 {
            return None;
        }
        let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|k| u8::from_str_radix(hex.get(k..k + 2)?, 16).ok()).collect();
        let mut data = Vec::with_capacity(side * side);
        flate2::read::DeflateDecoder::new(&bytes?[..]).read_to_end(&mut data).ok()?;
        (data.len() == side * side).then_some(Self { side, data })
    }
}

impl Serialize for UpliftPaint {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_text())
    }
}

impl<'de> Deserialize<'de> for UpliftPaint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::from_text(&s).ok_or_else(|| serde::de::Error::custom("not an uplift map"))
    }
}
