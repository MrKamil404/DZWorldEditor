//! UV2 of each face of the first LOD against the multi mask (`uv2stat <p3d> <mask.paa>`).
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let b = std::fs::read(&args[0]).unwrap();
    let lods = forest_core::odol::read(&b, |i, _| i == 0).unwrap();
    let l = &lods[0];
    let img = forest_core::paa::decode(&std::fs::read(&args[1]).unwrap(), 4096).unwrap();
    println!("verts {} uvs {} uvs2 {} faces {}", l.vertices.len(), l.uvs.len(), l.uvs2.len(), l.faces.len());
    let at = |uv: [f32; 2]| {
        let x = ((uv[0].rem_euclid(1.0)) * img.width as f32) as usize % img.width as usize;
        let y = ((uv[1].rem_euclid(1.0)) * img.height as f32) as usize % img.height as usize;
        let p = &img.rgba[(y * img.width as usize + x) * 4..][..3];
        format!("{:02x}{:02x}{:02x}", p[0], p[1], p[2])
    };
    let mut sum = std::collections::BTreeMap::new();
    for (fi, f) in l.faces.iter().enumerate() {
        let m = l.face_materials.get(fi).copied().unwrap_or(-1);
        let uvs: Vec<[f32; 2]> = f.iter().map(|v| l.uvs2.get(*v as usize).copied().unwrap_or([f32::NAN; 2])).collect();
        let zero = uvs.iter().all(|u| u[0] == 0.0 && u[1] == 0.0);
        let mut cols: Vec<String> = uvs.iter().map(|u| at(*u)).collect();
        cols.sort();
        cols.dedup();
        *sum.entry((m, zero, cols.join("/"))).or_insert(0) += 1;
    }
    for ((m, zero, c), n) in &sum {
        println!("m{m} zero={zero} {c}: {n}");
    }
    if args.len() < 3 { return; }
    for (fi, f) in l.faces.iter().enumerate().take(400) {
        let m = l.face_materials.get(fi).copied().unwrap_or(-1);
        let uv: Vec<String> = f.iter().map(|v| {
            let u = l.uvs2.get(*v as usize).copied().unwrap_or([f32::NAN; 2]);
            format!("({:.4},{:.4})={}", u[0], u[1], at(u))
        }).collect();
        let uv1: Vec<String> = f.iter().map(|v| {
            let u = l.uvs.get(*v as usize).copied().unwrap_or([f32::NAN; 2]);
            format!("({:.3},{:.3})", u[0], u[1])
        }).collect();
        println!("f{fi} m{m} uv2 {} | uv1 {}", uv.join(" "), uv1.join(" "));
    }
}
