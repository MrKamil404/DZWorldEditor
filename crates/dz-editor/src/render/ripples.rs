//! Ripples for the water when the game's own picture of them is not on the work drive.
//!
//! The same kind of picture as `Graphics\Textures\Water\dayzwater1_no.edds`: the slope of the
//! surface in red and green round 127, waves of many lengths whose crests run mostly along x,
//! and no seam where it repeats.

/// `size` x `size` pixels, RGBA.
pub(super) fn picture(size: usize) -> Vec<u8> {
    // Waves across the tile whole numbers of times, so both edges meet.
    let mut seed = 0x9E37_79B9u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let waves: Vec<(f32, f32, f32, f32)> = (0..90)
        .map(|_| {
            let length = 3.0 * 20f32.powf(next());
            let turn = (next() - 0.5) * 2.2;
            let (kx, ky) = ((length * turn.sin()).round(), (length * turn.cos()).round().max(1.0));
            (kx, ky, next() * std::f32::consts::TAU, 0.055 + 0.03 * next())
        })
        .collect();
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            let mut slope = [0.0f32; 2];
            for &(kx, ky, phase, a) in &waves {
                let s = ((kx * u + ky * v) * std::f32::consts::TAU + phase).cos() * a / kx.hypot(ky);
                slope[0] += s * kx;
                slope[1] += s * ky;
            }
            let byte = |s: f32| (127.0 + s.clamp(-1.0, 1.0) * 127.0).round() as u8;
            out.extend([byte(slope[0]), byte(slope[1]), 255, 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_ripples_repeat_without_a_seam() {
        let n = 128;
        let p = super::picture(n);
        let at = |x: usize, y: usize, c: usize| p[(y * n + x) * 4 + c] as f32;
        // The step over the edge is like the steps inside.
        let (mut edge, mut inside, mut mean, mut spread) = (0.0, 0.0, 0.0, 0.0);
        for i in 0..n {
            edge += (at(i, n - 1, 1) - at(i, 0, 1)).abs();
            inside += (at(i, 60, 1) - at(i, 61, 1)).abs();
            mean += at(i, i, 1);
            spread += (at(i, i, 1) - 127.0).abs();
        }
        assert!(edge < inside * 1.6, "{edge} {inside}");
        assert!((mean / n as f32 - 127.0).abs() < 12.0);
        assert!((15.0..60.0).contains(&(spread / n as f32)), "{}", spread / n as f32);
    }
}
