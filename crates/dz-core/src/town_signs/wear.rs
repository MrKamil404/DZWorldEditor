//! Years of weather on a painted board, in the way of the game's own signs
//! (`sign_start`/`sign_end`): paint that has faded and yellowed, spots of rust with a dark middle
//! and runs under them, paint that has come off to the metal at the edges, dirt that ran down,
//! scratches and a bullet hole here and there. Every sign has its own.

use crate::noise::Perlin;

type C = [f32; 3];

/// A spot of rust.
struct Spot {
    at: [f32; 2],
    r: f32,
    /// How far rust ran down from it, m.
    run: f32,
    lean: f32,
}

struct Scratch {
    from: [f32; 2],
    way: [f32; 2],
    long: f32,
}

pub(super) struct Wear {
    amount: f32,
    half: [f32; 2],
    broad: Perlin,
    fine: Perlin,
    spots: Vec<Spot>,
    holes: Vec<[f32; 2]>,
    scratches: Vec<Scratch>,
}

fn mix(a: C, b: C, t: f32) -> C {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn ramp(v: f32, from: f32, to: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Wear {
    /// The wear `amount` (0 to 1) of a board `half` its length and height.
    pub fn new(seed: u64, half: [f32; 2], amount: f32) -> Wear {
        let mut s = seed ^ 0x9E37_79B9_7F4A_7C15 | 1;
        let mut roll = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 24 & 0xffff) as f32 / 65535.0
        };
        let area = half[0] * half[1] * 4.0;
        let mut spots = Vec::new();
        // Rust comes in groups, most of them towards the ends and the upper edge.
        for _ in 0..((5.0 + 9.0 * area) * amount).round() as usize {
            let x = (roll() * 2.0 - 1.0) * half[0];
            let x = if roll() < 0.55 { x.signum() * (half[0] - (half[0] - x.abs()) * 0.45) } else { x };
            let y = half[1] * (1.0 - 1.8 * roll().powf(1.4));
            for _ in 0..2 + (roll() * 5.0) as usize {
                let big = roll().powi(3);
                let r = 0.0025 + 0.015 * big;
                spots.push(Spot { at: [x + (roll() - 0.5) * 0.09, y + (roll() - 0.5) * 0.11], r, run: if roll() < 0.45 { r * (3.0 + 8.0 * roll()) } else { 0.0 }, lean: (roll() - 0.5) * 0.12 });
            }
        }
        let holes = (0..(amount * 2.6 * roll()).round() as usize).map(|_| [(roll() * 1.7 - 0.85) * half[0], (roll() * 1.6 - 0.8) * half[1]]).collect::<Vec<_>>();
        spots.extend(holes.iter().map(|h| Spot { at: [h[0], h[1] - 0.004], r: 0.007, run: 0.05, lean: 0.0 }));
        let scratches = (0..(amount * 7.0).round() as usize).map(|_| {
            let a = roll() * std::f32::consts::TAU;
            Scratch { from: [(roll() * 2.0 - 1.0) * half[0], (roll() * 2.0 - 1.0) * half[1]], way: [a.cos(), a.sin() * 0.5], long: 0.04 + 0.16 * roll() }
        }).collect();
        Wear { amount, half, broad: Perlin::new(seed), fine: Perlin::new(seed ^ 0x5bd1), spots, holes, scratches }
    }

    /// How much of the paint has come off at `p`, `inside` metres from the edge of the board.
    pub fn off(&self, p: [f32; 2], inside: f32) -> f32 {
        let n = self.fine.fbm(p[0] * 11.0, p[1] * 11.0, 5, 0.6, 2.2);
        // More at the edges.
        let edge = (1.0 - inside / 0.05).clamp(0.0, 1.0) * 0.17;
        ramp(n + edge, 0.62 - 0.31 * self.amount, 0.66 - 0.31 * self.amount) * ramp(self.amount, 0.0, 0.12)
    }

    /// Paint a brush put on a board with a picture, whose light at `p` is `light` times its mean:
    /// how much of it is left, and how light it is.
    pub fn brushed(&self, p: [f32; 2], inside: f32, light: f32) -> (f32, f32) {
        let a = self.amount;
        let thin = self.fine.fbm(p[0] * 9.0, p[1] * 90.0, 4, 0.6, 2.1);
        let worn = self.broad.fbm(p[0] * 6.0, p[1] * 9.0, 4, 0.6, 2.1);
        let left = (1.0 - self.off(p, inside)) * (1.0 - a * (0.12 + 0.85 * ramp(thin * 0.6 + worn, 0.05, 0.6)));
        let cracks = 1.0 - ramp(a, 0.0, 0.3) * (1.0 - ramp(light, 0.45, 0.8));
        (left * cracks, 1.0 + a * 0.9 * (light.clamp(0.4, 1.1) - 1.0) - a * 0.08)
    }

    /// The paint `c` at `p` with the years on it.
    pub fn on(&self, c: C, p: [f32; 2], inside: f32) -> C {
        let a = self.amount;
        if a <= 0.0 {
            return c;
        }
        let broad = self.broad.fbm(p[0] * 2.0, p[1] * 2.6, 5, 0.55, 2.1);
        let grain = self.fine.fbm(p[0] * 60.0, p[1] * 60.0, 3, 0.6, 2.1);
        // The sun: less colour, lighter and a little yellow.
        let grey = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
        let pale = [grey * 0.55 + 104.0, grey * 0.55 + 98.0, grey * 0.55 + 80.0];
        let mut c = mix(c, pale, a * (0.36 + 0.4 * broad));
        for v in &mut c {
            *v *= 1.0 + grain * 0.10 * a;
        }
        // Dirt: runs down from the upper edge, and lies along the lower one.
        let down = (self.half[1] - p[1]) / (self.half[1] * 2.0);
        let runs = self.broad.fbm(p[0] * 26.0 + 40.0, p[1] * 1.6, 4, 0.6, 2.0);
        c = mix(c, [58.0, 52.0, 40.0], a * ramp(runs, 0.02, 0.5) * (0.75 - 0.4 * down));
        c = mix(c, [70.0, 64.0, 46.0], a * (0.55 * ramp(0.05 - inside, 0.0, 0.05) + 0.4 * ramp(down + broad * 0.5, 0.72, 1.15) + 0.35 * ramp(broad, 0.1, 0.6)));
        // Bare metal where the paint is off, with rust round it.
        let off = self.off(p, inside);
        let metal = mix([126.0, 122.0, 114.0], [112.0, 62.0, 36.0], ramp(self.broad.fbm(p[0] * 7.0 + 9.0, p[1] * 7.0, 4, 0.6, 2.1), -0.25, 0.25));
        c = mix(c, metal, off * 0.92);
        for s in &self.scratches {
            let d = [p[0] - s.from[0], p[1] - s.from[1]];
            let along = d[0] * s.way[0] + d[1] * s.way[1];
            if (0.0..s.long).contains(&along) {
                let across = (d[0] * s.way[1] - d[1] * s.way[0] + grain * 0.0015).abs();
                c = mix(c, [150.0, 146.0, 136.0], 0.6 * a * (1.0 - across / 0.0016).max(0.0));
            }
        }
        for s in &self.spots {
            let d = [p[0] - s.at[0], p[1] - s.at[1]];
            if d[0].abs() > 0.06 || d[1] > 0.06 || d[1] < -0.25 {
                continue;
            }
            // Uneven edges.
            let rough = 1.0 + 0.9 * self.fine.fbm(p[0] * 55.0, p[1] * 55.0, 3, 0.6, 2.2);
            let r = d[0].hypot(d[1]) / (s.r * rough.max(0.3));
            c = mix(c, [150.0, 82.0, 38.0], 0.75 * ramp(1.9 - r, 0.0, 1.1));
            if s.run > 0.0 && d[1] < 0.0 && -d[1] < s.run {
                let left = 1.0 + d[1] / s.run;
                let x = (d[0] - d[1] * s.lean).abs() / (s.r * (0.35 + 0.35 * left));
                c = mix(c, [128.0, 66.0, 30.0], 0.6 * left * ramp(1.2 - x, 0.0, 0.8));
            }
            c = mix(c, [62.0, 26.0, 17.0], 0.95 * ramp(1.05 - r, 0.0, 0.45));
        }
        for h in &self.holes {
            let r = (p[0] - h[0]).hypot(p[1] - h[1]) * (1.0 + grain * 0.3);
            c = mix(c, [150.0, 146.0, 138.0], ramp(0.0085 - r, 0.0, 0.002));
            c = mix(c, [12.0, 11.0, 10.0], ramp(0.0050 - r, 0.0, 0.0012));
        }
        c
    }
}
