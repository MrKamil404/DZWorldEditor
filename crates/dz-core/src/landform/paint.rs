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
        self.dab_shaped(u, v, radius, value, strength, falloff, crate::edit::BrushShape::Circle, None)
    }

    /// Like [`dab`](Self::dab), using a brush outline `shape` or a picture/terrain `stamp`.
    /// Signed terrain stamps (values in -1..1) push positive relief towards `value` and negative
    /// relief towards `1 - value`.
    pub fn dab_shaped(
        &mut self,
        u: f32,
        v: f32,
        radius: f32,
        value: f32,
        strength: f32,
        falloff: f32,
        shape: crate::edit::BrushShape,
        stamp: Option<&crate::edit::Stamp>,
    ) -> bool {
        let n = self.side as f32;
        let r = (radius * n).max(0.5);
        let (cx, cy) = (u * n - 0.5, v * n - 0.5);
        let (x0, x1) = (((cx - r).floor().max(0.0)) as usize, ((cx + r).ceil().min(n - 1.0)).max(0.0) as usize);
        let (y0, y1) = (((cy - r).floor().max(0.0)) as usize, ((cy + r).ceil().min(n - 1.0)).max(0.0) as usize);
        let target = (value.clamp(0.0, 1.0) * 255.0).round();
        let inv_target = 255.0 - target;
        let strength = strength.clamp(0.0, 1.0);
        let soft = falloff.clamp(0.0, 1.0);
        let mut changed = false;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let (w, goal) = match stamp {
                    Some(s) => {
                        let sv = s.sample(dx / r, -dy / r);
                        if sv == 0.0 {
                            continue;
                        }
                        if sv >= 0.0 { (sv.min(1.0), target) } else { ((-sv).min(1.0), inv_target) }
                    }
                    None => {
                        let d = shape.distance(dx, dy) / r;
                        if d > 1.0 {
                            continue;
                        }
                        let w = if d <= 1.0 - soft { 1.0 } else { let t = (1.0 - d) / soft.max(1e-3); t * t * (3.0 - 2.0 * t) };
                        (w, target)
                    }
                };
                let k = y * self.side + x;
                let old = self.data[k] as f32;
                let new = (old + (goal - old) * (w * strength)).round().clamp(0.0, 255.0) as u8;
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

}

/// A square picture of bytes as text for the project file: its side and the packed bytes.
pub(crate) fn to_text(side: usize, data: &[u8]) -> String {
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = z.write_all(data);
    let bytes = z.finish().unwrap_or_default();
    let mut s = format!("{side}:");
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// The picture [`to_text`] wrote; `None` when it is not one.
pub(crate) fn from_text(s: &str) -> Option<(usize, Vec<u8>)> {
    let (side, hex) = s.split_once(':')?;
    let side: usize = side.parse().ok()?;
    if !(16..=4096).contains(&side) || hex.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|k| u8::from_str_radix(hex.get(k..k + 2)?, 16).ok()).collect();
    let mut data = Vec::with_capacity(side * side);
    flate2::read::DeflateDecoder::new(&bytes?[..]).read_to_end(&mut data).ok()?;
    (data.len() == side * side).then_some((side, data))
}

impl Serialize for UpliftPaint {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&to_text(self.side, &self.data))
    }
}

impl<'de> Deserialize<'de> for UpliftPaint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        from_text(&s).map(|(side, data)| Self { side, data }).ok_or_else(|| serde::de::Error::custom("not an uplift map"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{BrushShape, Stamp};

    #[test]
    fn dab_shaped_applies_square_and_signed_stamp() {
        let mut p = UpliftPaint::new(64);
        assert!(p.dab_shaped(0.5, 0.5, 0.25, 1.0, 1.0, 0.0, BrushShape::Square, None));
        // Corners of the square (0.7, 0.7) are inside a square of radius 0.25, unlike a circle.
        assert!(p.sample(0.7, 0.7) > 0.9);

        // Signed stamp: left half +1, right half -1. Start at mid uplift (0.5).
        let mut p2 = UpliftPaint::new(64);
        p2.data.fill(128);
        let stamp = Stamp { width: 2, height: 1, data: vec![1.0, -1.0] };
        assert!(p2.dab_shaped(0.5, 0.5, 0.25, 1.0, 0.8, 0.0, BrushShape::Circle, Some(&stamp)));
        assert!(p2.sample(0.35, 0.5) > 0.75, "positive half should rise");
        assert!(p2.sample(0.65, 0.5) < 0.25, "negative half should lower");
    }
}
