//! Turns an FBX, OBJ or glTF file into a P3D model with its textures and materials.
//!
//! cargo run --release -p dz-core --example import_model -- <file> <out root> <game folder> <name> [--road] [--directx]
//!
//! The files go under `<out root>\<game folder>`, as they would go under P:\.

use dz_core::model_import::{self, p3d};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags: Vec<&String> = args.iter().filter(|a| a.starts_with("--")).collect();
    let args: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let [file, root, folder, name] = args[..] else {
        anyhow::bail!("usage: import_model <file> <out root> <game folder> <name> [--road] [--directx]");
    };
    let scene = model_import::read(Path::new(file))?;
    println!("Read {} meshes, {} empties, {} materials", scene.meshes.len(), scene.points.len(), scene.materials.len());
    for m in &scene.meshes {
        println!("  {} ({:?}): {} triangles", m.name, model_import::role(&m.name), m.triangles.len());
    }
    if let Some((lo, hi)) = scene.bounds() {
        println!("  box {lo:?} .. {hi:?}");
    }
    let o = p3d::Options { folder: folder.to_string(), name: name.to_string(), road: flags.iter().any(|f| *f == "--road"), normal_directx: flags.iter().any(|f| *f == "--directx"), ..Default::default() };
    let built = p3d::build(&scene, &o)?;
    for l in &built.model.lods {
        println!("LOD {:e}: {} points, {} faces", l.resolution, l.points.len(), l.faces.len());
        for (n, p) in l.selection_centres().iter().filter(|(n, _)| !n.starts_with("Component")) {
            println!("    {n} {p:?}");
        }
    }
    for w in &built.warnings {
        println!("note: {w}");
    }
    let model = p3d::model_path(&o);
    built.write(Path::new(root), &model)?;
    println!("Wrote {model}, {} pictures and {} materials under {root}", built.pictures.len(), built.materials.len());
    Ok(())
}
