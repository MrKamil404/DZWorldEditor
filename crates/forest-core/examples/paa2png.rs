//! Saves PAA files as PNG (`paa2png <out dir> <file.paa>...`).
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for f in &args[1..] {
        let Some(img) = std::fs::read(f).ok().and_then(|b| forest_core::paa::decode(&b, 512).ok()) else {
            println!("{f}: unreadable");
            continue;
        };
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        let a: Vec<u8> = img.rgba.chunks_exact(4).map(|p| p[3]).collect();
        let (mn, mx) = (a.iter().min().unwrap(), a.iter().max().unwrap());
        println!("{name}: {}x{} alpha {mn}..{mx}", img.width, img.height);
        let rgb: Vec<u8> = img.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], p[3]]).collect();
        let _ = image::save_buffer(format!("{}/{name}.png", args[0]), &rgb, img.width, img.height, image::ColorType::Rgba8);
    }
}
