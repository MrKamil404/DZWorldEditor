//! Measures the ivy models of the game for `dz_core::ivy`: where on its plane each model has
//! leaves, read from its mesh and the alpha of its texture on `P:\`.
//! `ivy_shapes` prints the shapes as they stand in `ivy.rs` and, for each model, which way its
//! leaves face.
use dz_core::model_info::ModelDb;

/// Side of a cell of a shape, in metres (`SHAPE_CELL` in `ivy.rs`).
const CELL: f32 = 0.2;
/// Samples along a side of a cell.
const SUB: usize = 8;

fn main() -> anyhow::Result<()> {
    let db = ModelDb::new("P:\\");
    let tex = forest_core::paa::decode(&std::fs::read(r"P:\DZ\plants_bliss\building\data\poison_ivy_ca.paa")?, 1024)?;
    let alpha = |u: f32, v: f32| {
        let x = ((u.rem_euclid(1.0) * tex.width as f32) as usize).min(tex.width as usize - 1);
        let y = ((v.rem_euclid(1.0) * tex.height as f32) as usize).min(tex.height as usize - 1);
        tex.rgba[(y * tex.width as usize + x) * 4 + 3]
    };
    // Leaves lie in the plane of X and Z of their model, dry stems stand in the one of X and Y.
    for (names, up) in [("a b c2 d f g h i j k l m n p r s t u v x", 2), ("dry_b dry_c dry_d dry_f dry_g dry_h dry_i dry_j", 1)] {
        for name in names.split(' ') {
            let model = format!(r"dz\plants_bliss\building\ivy_{name}.p3d");
            let mesh = dayz_road_tool::mesh3d::parse(&std::fs::read(db.file(&model))?)?;
            let depth = 3 - up;
            let s = CELL / SUB as f32;
            let mut hit = std::collections::HashSet::new();
            let (mut facing, mut all) = (0.0f32, 0.0f32);
            for f in &mesh.surfaces {
                for (p, t) in f.positions.chunks_exact(3).zip(f.uvs.chunks_exact(3)) {
                    let at = |k: usize| [p[k][0], p[k][up]];
                    let (a, b, c) = (at(0), at(1), at(2));
                    let e = [0, 1].map(|k| [p[k + 1][0] - p[0][0], p[k + 1][1] - p[0][1], p[k + 1][2] - p[0][2]]);
                    let n = [e[0][1] * e[1][2] - e[0][2] * e[1][1], e[0][2] * e[1][0] - e[0][0] * e[1][2], e[0][0] * e[1][1] - e[0][1] * e[1][0]];
                    facing += n[depth];
                    all += n[depth].abs();
                    let den = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                    if den.abs() < 1e-7 {
                        continue;
                    }
                    let range = |k: usize| {
                        let lo = a[k].min(b[k]).min(c[k]);
                        let hi = a[k].max(b[k]).max(c[k]);
                        (lo / s).floor() as i32..=(hi / s).ceil() as i32
                    };
                    for j in range(1) {
                        for i in range(0) {
                            let q = [(i as f32 + 0.5) * s, (j as f32 + 0.5) * s];
                            let g = ((q[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (q[1] - a[1])) / den;
                            let h = ((b[0] - a[0]) * (q[1] - a[1]) - (q[0] - a[0]) * (b[1] - a[1])) / den;
                            if g < 0.0 || h < 0.0 || g + h > 1.0 {
                                continue;
                            }
                            let uv = [0, 1].map(|k| t[0][k] + g * (t[1][k] - t[0][k]) + h * (t[2][k] - t[0][k]));
                            if alpha(uv[0], uv[1]) > 110 {
                                hit.insert((i, j));
                            }
                        }
                    }
                }
            }
            let mut cells = std::collections::BTreeMap::new();
            for (i, j) in hit {
                *cells.entry((i.div_euclid(SUB as i32), j.div_euclid(SUB as i32))).or_insert(0usize) += 1;
            }
            let (dense, thin) = if up == 2 { (0.35, 0.08) } else { (0.08, 0.03) };
            let share = |c: &(i32, i32)| cells.get(c).copied().unwrap_or(0) as f32 / (SUB * SUB) as f32;
            let kept: Vec<(i32, i32)> = cells.keys().copied().filter(|c| share(c) >= thin).collect();
            let (x0, x1) = (kept.iter().map(|c| c.0).min().unwrap(), kept.iter().map(|c| c.0).max().unwrap());
            let (y0, y1) = (kept.iter().map(|c| c.1).min().unwrap(), kept.iter().map(|c| c.1).max().unwrap());
            println!("// {name}: faces its depth axis by {:.2}", facing / all.max(1e-6));
            println!("Shape {{ x: {x0}, y: {y0}, rows: &[");
            for y in (y0..=y1).rev() {
                let row: String = (x0..=x1).map(|x| match share(&(x, y)) { v if v >= dense => '#', v if v >= thin => '+', _ => '.' }).collect();
                println!("    \"{row}\",");
            }
            println!("] }}");
        }
    }
    Ok(())
}
