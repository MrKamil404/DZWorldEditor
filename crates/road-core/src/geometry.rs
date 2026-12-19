use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
pub type Point = [f64; 2];
pub fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}
pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn mul(a: Point, t: f64) -> Point {
    [a[0] * t, a[1] * t]
}
pub fn norm(a: Point) -> f64 {
    a[0].hypot(a[1])
}
pub fn rotate(a: Point, t: f64) -> Point {
    [
        a[0] * t.cos() - a[1] * t.sin(),
        a[0] * t.sin() + a[1] * t.cos(),
    ]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn unit(a: Point) -> Point {
    mul(a, 1.0 / norm(a).max(1e-12))
}
#[derive(Clone, Copy, Debug)]
pub struct Port {
    pub p: Point,
    pub outward: Point,
}
#[derive(Clone, Debug)]
pub struct Model {
    pub triangles: Vec<[Point; 3]>,
    pub ports: [Option<Port>; 4],
    pub line: Vec<Point>,
    pub length: f64,
    pub source: String,
    /// The P3D file the model was read from, for the 3D view.
    pub file: Option<std::path::PathBuf>,
}

pub fn read_mlod(path: &Path) -> Result<Model> {
    let bytes = fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    parse_mlod(&bytes).with_context(|| format!("Invalid model {}", path.display()))
}
#[derive(Debug)]
pub struct NonMlod {
    format: String,
}
impl std::fmt::Display for NonMlod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "P3D model is not MLOD (format {}). Road preview requires unbinarized MLOD models.",
            self.format
        )
    }
}
impl std::error::Error for NonMlod {}
fn parse_mlod(bytes: &[u8]) -> Result<Model> {
    if !bytes.starts_with(b"MLOD") {
        let format = if bytes.starts_with(b"ODOL") {
            "ODOL".to_owned()
        } else {
            format!("{:02X?}", &bytes[..bytes.len().min(4)])
        };
        return Err(NonMlod { format }.into());
    }
    use forest_core::mlod;
    let model = mlod::Model::read(bytes).map_err(anyhow::Error::msg)?;
    let flat = |p: [f32; 3]| [p[0] as f64, p[2] as f64];
    let memory: HashMap<String, Point> = model
        .lods
        .iter()
        .find(|l| (l.resolution / mlod::LOD_MEMORY - 1.).abs() < 0.1)
        .map(|l| l.selection_centres().into_iter().map(|(name, p)| (name.to_uppercase(), flat(p))).collect())
        .unwrap_or_default();
    let visual = model.visual().context("No visual mesh in MLOD")?;
    let verts: Vec<Point> = visual.points.iter().map(|p| flat(p.0)).collect();
    if verts.iter().flatten().any(|c| !c.is_finite()) {
        bail!("Non-finite vertex")
    }
    let triangles = visual
        .faces
        .iter()
        .flat_map(|f| {
            let c = f.corners();
            (1..c.len() - 1).map(|i| [c[0], c[i], c[i + 1]].map(|v| verts[v.point as usize]))
        })
        .collect();
    let center = mul(
        verts.iter().copied().fold([0., 0.], add),
        1. / verts.len().max(1) as f64,
    );
    let ports = memory_ports(&memory, center);
    let (line, length) = centerline(ports);
    if ports[0].is_none() || ports[1].is_none() {
        bail!("Missing LB/PB/LE/PE connection selections")
    }
    Ok(Model {
        file: None,
        triangles,
        ports,
        line,
        length,
        source: "MLOD".into(),
    })
}

/// Connection ports from the memory points of a road model: begin (LB/PB), end (LE/PE) and
/// the side arms of crossroads, left (LH/LD) and right (PH/PD). Each port lies between its
/// pair of points and faces away from the middle of the model.
fn memory_ports(memory: &HashMap<String, Point>, center: Point) -> [Option<Port>; 4] {
    let pairs = [("LB", "PB"), ("LE", "PE"), ("LH", "LD"), ("PH", "PD")];
    let mut ports = [None; 4];
    for (i, (a, b)) in pairs.iter().enumerate() {
        if let (Some(a), Some(b)) = (memory.get(*a), memory.get(*b)) {
            let p = mul(add(*a, *b), 0.5);
            let edge = sub(*b, *a);
            let mut out = unit([-edge[1], edge[0]]);
            if dot(out, sub(p, center)) < 0. {
                out = mul(out, -1.)
            }
            ports[i] = Some(Port { p, outward: out });
        }
    }
    ports
}

/// A road piece shipped only binarised (ODOL), measured from its memory points like an
/// MLOD one; the triangles come from its most detailed visual LOD.
pub fn odol_road_model(bytes: &[u8]) -> Result<Model> {
    use crate::odol;
    let lods = odol::read(bytes, |i, r| i == 0 || r == odol::MEMORY)?;
    // ODOL vertices are stored relative to the model's bounding centre, whereas road pieces
    // are placed by their MLOD origin (matching `parse_mlod`, `filename_model`, and the WRP
    // exporter which adds `bounding_center` back).
    let c = odol::bounding_center(bytes).unwrap_or([0.0; 3]);
    let flat = |v: [f32; 3]| [(v[0] + c[0]) as f64, (v[2] + c[2]) as f64];
    let memory = lods.iter().find(|l| l.resolution == odol::MEMORY).context("ODOL road model has no memory LOD")?;
    let mut points = HashMap::new();
    for (name, indices) in &memory.selections {
        let chosen: Vec<Point> = indices.iter().filter_map(|&i| memory.vertices.get(i as usize)).map(|&v| flat(v)).collect();
        if !chosen.is_empty() {
            let n = chosen.len() as f64;
            points.insert(name.to_uppercase(), mul(chosen.into_iter().fold([0., 0.], add), 1. / n));
        }
    }
    let visual = lods.first().filter(|l| l.resolution != odol::MEMORY).context("ODOL road model has no visual LOD")?;
    let verts: Vec<Point> = visual.vertices.iter().map(|&v| flat(v)).collect();
    ensure!(!verts.is_empty(), "ODOL road model has no vertices");
    let center = mul(verts.iter().copied().fold([0., 0.], add), 1. / verts.len() as f64);
    let ports = memory_ports(&points, center);
    if ports[0].is_none() || ports[1].is_none() {
        bail!("Missing LB/PB/LE/PE connection selections")
    }
    let triangles = visual
        .faces
        .iter()
        .filter(|f| f.len() >= 3 && f.iter().all(|&i| (i as usize) < verts.len()))
        .flat_map(|f| (1..f.len() - 1).map(|i| [verts[f[0] as usize], verts[f[i] as usize], verts[f[i + 1] as usize]]))
        .collect();
    let (line, length) = centerline(ports);
    Ok(Model { file: None, triangles, ports, line, length, source: "ODOL".into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_realistic_memory_connectors_instead_of_filename_length() {
        // Synthetic standard MLOD with a 6.25 m strip and four named ports.
        // This exercises binary parsing, selection weights and coordinate axes.
        use forest_core::mlod;
        let verts = [
            [4.5f32, 0., 0.],
            [4.5, 0., 6.25],
            [-4.5, 0., 6.25],
            [-4.5, 0., 0.],
        ];
        let mut visual = mlod::Lod::new(0.);
        visual.add_triangles(&verts, &[[0.; 2]; 4], &[[0, 1, 2], [0, 2, 3]], 0, "", "");
        let mut memory = mlod::Lod::new(mlod::LOD_MEMORY);
        memory.add_points(&verts, 0);
        for (name, index) in [("LB", 3), ("PB", 0), ("LE", 2), ("PE", 1)] {
            memory.add_selection(name, &[index]);
        }
        let mut b = mlod::Model { lods: vec![visual, memory] }.write();
        let model = parse_mlod(&b).unwrap();
        assert!((model.length - 6.25).abs() < 1e-8);
        assert_eq!(model.triangles.len(), 2);
        assert_eq!(model.ports[0].unwrap().p, [0., 0.]);
        assert_eq!(model.ports[1].unwrap().p, [0., 6.25]);
        b.truncate(b.len() - 9);
        assert!(parse_mlod(&b).is_err());
        assert!(parse_mlod(b"ODOL").is_err());
    }
    #[test]
    fn corner_can_connect_from_either_end_without_gaps() {
        let model = filename_model("asf2_30 25.p3d").unwrap();
        assert!((model.length - 25. * std::f64::consts::PI / 6.).abs() < 1e-8);
        let connection = Port {
            p: [100., 200.],
            outward: [0., 1.],
        };
        for (reverse, sign) in [(false, 1.), (true, -1.)] {
            let mut shape = Shape::default();
            let end = shape.append(&model, connection, reverse).unwrap();
            assert!(
                (end.p[0] - (100. + sign * 25. * (1. - (std::f64::consts::PI / 6.).cos()))).abs()
                    < 1e-7
            );
            assert!((end.p[1] - 212.5).abs() < 1e-7);
            let line = &shape.lines[0];
            let entry = if reverse {
                line.last().unwrap()
            } else {
                &line[0]
            };
            assert!(norm(sub(*entry, connection.p)) < 1e-8);
        }
        assert!(
            (filename_model("asf2_0 2000.p3d").unwrap().length - 2000. * 0.5f64.to_radians()).abs()
                < 1e-8
        );
        assert_eq!(filename_model("asf2_6konec.p3d").unwrap().length, 6.25);
        assert!(filename_model("unknown.p3d").is_err());
    }
}
fn centerline(ports: [Option<Port>; 4]) -> (Vec<Point>, f64) {
    let (Some(b), Some(e)) = (ports[0], ports[1]) else {
        return (vec![], 0.);
    };
    let a = mul(b.outward, -1.);
    let z = e.outward;
    let turn = (a[0] * z[1] - a[1] * z[0]).atan2(dot(a, z));
    let chord = norm(sub(e.p, b.p));
    if turn.abs() < 1e-6 {
        return (vec![b.p, e.p], chord);
    }
    let radius = chord / (2. * (turn.abs() / 2.).sin());
    let sign = turn.signum();
    let c = add(b.p, mul([-a[1], a[0]], radius * sign));
    let radial = sub(b.p, c);
    let steps = (turn.abs().to_degrees() / 2.).ceil().max(2.) as usize;
    let mut line: Vec<_> = (0..=steps)
        .map(|i| add(c, rotate(radial, turn * i as f64 / steps as f64)))
        .collect();
    *line.last_mut().unwrap() = e.p;
    (line, radius * turn.abs())
}
pub fn filename_model(name: &str) -> Result<Model> {
    let file = name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .to_lowercase();
    let stem = file
        .strip_suffix(".p3d")
        .unwrap_or(&file)
        .trim_end_matches("_crosswalk");
    let tail = stem
        .rsplit('_')
        .next()
        .context("Missing model parameters")?;
    let words: Vec<_> = tail.split_whitespace().collect();
    let first: f64 = words
        .first()
        .context("Missing length")?
        .trim_end_matches("konec")
        .parse()
        .context("Unknown model naming")?;
    let width = if stem.starts_with("asf1") {
        12.
    } else if stem.starts_with("asf2") {
        9.
    } else if stem.starts_with("asf3") {
        7.
    } else if stem.starts_with("grav") {
        6.
    } else {
        5.
    };
    let (len, turn) = if words.len() == 2 {
        let radius: f64 = words[1].parse()?;
        let angle = if first == 0. { 0.5 } else { first };
        let turn = -angle.to_radians();
        (radius * turn.abs(), turn)
    } else {
        let len = if first == 6. {
            6.25
        } else if first == 12. {
            12.5
        } else {
            first
        };
        (len, 0.)
    };
    if !len.is_finite() || len <= 0. || !turn.is_finite() {
        bail!("Invalid filename geometry")
    }
    let n = (turn.abs().to_degrees() / 2.).ceil().max(1.) as usize;
    let mut line = Vec::new();
    let mut sides = Vec::new();
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let a = turn * t;
        let p = if turn.abs() < 1e-9 {
            [0., len * t]
        } else {
            let radius = len / turn.abs();
            [radius * (1. - a.cos()), radius * (-a.sin())]
        };
        let tangent = rotate([0., 1.], a);
        let right = [tangent[1], -tangent[0]];
        line.push(p);
        sides.push([
            add(p, mul(right, width / 2.)),
            sub(p, mul(right, width / 2.)),
        ]);
    }
    let mut triangles = Vec::new();
    for i in 0..n {
        let [a, b] = sides[i];
        let [c, d] = sides[i + 1];
        triangles.push([a, b, c]);
        triangles.push([b, d, c]);
    }
    let end = *line.last().unwrap();
    Ok(Model {
        file: None,
        triangles,
        ports: [
            Some(Port {
                p: [0., 0.],
                outward: [0., -1.],
            }),
            Some(Port {
                p: end,
                outward: rotate([0., 1.], turn),
            }),
            None,
            None,
        ],
        line,
        length: len,
        source: "nazwa pliku".into(),
    })
}
#[derive(Default)]
pub struct Library {
    pub root: PathBuf,
    cache: HashMap<String, Model>,
}
impl Library {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            cache: HashMap::new(),
        }
    }
    pub fn model(&mut self, name: &str) -> Result<Model> {
        let file = name
            .rsplit(['\\', '/'])
            .next()
            .context("Missing model file")?;
        let key = file.to_lowercase();
        if let Some(m) = self.cache.get(&key) {
            return Ok(m.clone());
        };
        let requested = PathBuf::from(name.replace('/', "\\"));
        let configured = self.root.join(file);
        // A path such as `dz\structures_sakhal\roads\parts\x.p3d` lies on the drive that
        // holds the configured folder.
        // The same goes for a path on another drive letter than the work drive's (a project
        // made with `P:` opened where the work drive is `D:`).
        let relative = crate::drive::without_drive(&requested);
        let on_drive = relative.parent().is_some_and(|p| !p.as_os_str().is_empty())
            .then(|| self.root.ancestors().chain(std::iter::once(crate::drive::work_drive().as_path())).map(|a| a.join(&relative)).find(|p| p.exists()))
            .flatten();
        let path = if configured.exists() {
            configured
        } else if requested.is_absolute() && requested.exists() {
            requested
        } else if let Some(found) = on_drive {
            found
        } else {
            configured
        };
        let model = if path.exists() {
            match read_mlod(&path) {
                // Binarised models: tracks, road pieces measured from their memory points,
                // and other railway objects (crossing decks) that only need a footprint.
                Err(e) if e.root_cause().is::<NonMlod>() => {
                    let bytes = fs::read(&path)?;
                    match crate::rails::track_model(&bytes) {
                        Ok(model) => model,
                        Err(t) if t.is::<crate::rails::NotTrack>() => {
                            if key.starts_with("rail_") || key.starts_with("bridge_") {
                                crate::rails::object_model(&bytes)?
                            } else {
                                odol_road_model(&bytes).map_err(|_| e)?
                            }
                        }
                        Err(t) => return Err(t.context(format!("Nieprawidłowy model toru {}", path.display()))),
                    }
                }
                result => result?,
            }
        } else {
            filename_model(name)?
        };
        let mut model = model;
        if model.file.is_none() && path.exists() {
            model.file = Some(path);
        }
        self.cache.insert(key, model.clone());
        Ok(model)
    }
}
#[derive(Clone, Default, Serialize)]
pub struct Shape {
    pub triangles: Vec<[Point; 3]>,
    pub lines: Vec<Vec<Point>>,
    pub length: f64,
    pub mlod_parts: usize,
    pub filename_parts: usize,
    pub warnings: Vec<String>,
    pub non_mlod_models: Vec<String>,
    /// Where each part with a known P3D file was put: file, rotation, translation.
    #[serde(skip)]
    pub placements: Vec<(std::path::PathBuf, f64, Point)>,
}
impl Shape {
    pub fn place(&mut self, m: &Model, angle: f64, translation: Point) -> [Option<Port>; 4] {
        let tr = |p| add(rotate(p, angle), translation);
        if let Some(file) = &m.file {
            self.placements.push((file.clone(), angle, translation));
        }
        self.triangles.extend(m.triangles.iter().map(|t| t.map(tr)));
        if !m.line.is_empty() {
            self.lines.push(m.line.iter().copied().map(tr).collect())
        }
        self.length += m.length;
        if m.source == "MLOD" {
            self.mlod_parts += 1
        } else {
            self.filename_parts += 1
        };
        m.ports.map(|p| {
            p.map(|p| Port {
                p: tr(p.p),
                outward: rotate(p.outward, angle),
            })
        })
    }
    pub fn append(&mut self, m: &Model, at: Port, reverse: bool) -> Result<Port> {
        let entry = if reverse { 1 } else { 0 };
        let exit = 1 - entry;
        let from = m.ports[entry].context("Missing part entry port")?;
        let target = mul(at.outward, -1.);
        let angle = target[1].atan2(target[0]) - from.outward[1].atan2(from.outward[0]);
        let ports = self.place(m, angle, sub(at.p, rotate(from.p, angle)));
        ports[exit].context("Missing part exit port")
    }
}
