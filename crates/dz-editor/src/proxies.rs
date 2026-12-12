//! Models a building places through proxies in its visual LOD: the furniture and fittings the
//! game shows inside it. Proxies of the other LODs (geometry, fire, memory, roadway…) are not
//! read.
use dz_core::model_info::ModelDb;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Condvar, Mutex};

/// One model placed in a building, in the building's model coordinates.
pub struct ProxyPlace {
    /// Index into [`Proxies::models`].
    pub model: u32,
    /// Images of the model's axes.
    pub axes: [[f32; 3]; 3],
    pub at: [f32; 3],
}

type Found = (String, Vec<ProxyPlace>);

struct ProxyJob {
    key: String,
    file: PathBuf,
    center: [f32; 3],
    ctx: eframe::egui::Context,
}

/// The proxies of the building models seen so far, read off the interface thread.
pub struct Proxies {
    /// Paths of the models proxies place.
    pub models: Vec<String>,
    index: HashMap<String, u32>,
    of: HashMap<String, Arc<Vec<ProxyPlace>>>,
    pending: HashSet<String>,
    queue: Arc<(Mutex<VecDeque<ProxyJob>>, Condvar)>,
    workers_started: bool,
    tx: mpsc::Sender<(String, Vec<(String, [f32; 12])>, [f32; 3])>,
    rx: mpsc::Receiver<(String, Vec<(String, [f32; 12])>, [f32; 3])>,
    /// Goes up whenever the proxies of another model come in.
    pub rev: u64,
}

impl Default for Proxies {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            models: Vec::new(),
            index: HashMap::new(),
            of: HashMap::new(),
            pending: HashSet::new(),
            queue: Arc::new((Mutex::new(VecDeque::new()), Condvar::new())),
            workers_started: false,
            tx,
            rx,
            rev: 0,
        }
    }
}

/// The path a proxy names, as the model database spells paths.
fn model_path(name: &str) -> String {
    let p = name.trim().trim_start_matches(['\\', '/']).replace('/', "\\").to_ascii_lowercase();
    if p.ends_with(".p3d") { p } else { format!("{p}.p3d") }
}

impl Proxies {
    fn ensure_workers(&mut self) {
        if self.workers_started {
            return;
        }
        self.workers_started = true;
        let workers = std::thread::available_parallelism().map(|n| n.get().clamp(1, 2)).unwrap_or(2);
        for _ in 0..workers {
            let queue = self.queue.clone();
            let tx = self.tx.clone();
            std::thread::spawn(move || loop {
                let job = {
                    let (lock, wake) = &*queue;
                    let mut g = lock.lock().unwrap();
                    loop {
                        if let Some(j) = g.pop_front() {
                            break j;
                        }
                        g = wake.wait(g).unwrap();
                    }
                };
                // Models saved by Object Builder (MLOD) have their proxies where the mesh is; the
                // binarised ones less the centre the mesh is drawn with.
                let (list, centred) = forest_core::model3d::visual_proxies(&job.file).unwrap_or_default();
                let _ = tx.send((job.key, list, if centred { job.center } else { [0.0; 3] }));
                job.ctx.request_repaint();
            });
        }
    }

    /// The proxies of the model at `path`, once they are read; the first ask starts the reading.
    pub fn get(&mut self, path: &str, db: &ModelDb, ctx: &eframe::egui::Context) -> Option<Arc<Vec<ProxyPlace>>> {
        let key = path.to_ascii_lowercase();
        if let Some(found) = self.of.get(&key) {
            return Some(found.clone());
        }
        if self.pending.insert(key.clone()) {
            self.ensure_workers();
            let job = ProxyJob { key, file: db.file(path), center: db.get(path).center, ctx: ctx.clone() };
            let (lock, wake) = &*self.queue;
            lock.lock().unwrap().push_back(job);
            wake.notify_one();
        }
        None
    }

    /// Takes in what the readers found. True when something came in.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((parent, list, center)) = self.rx.try_recv() {
            let found: Found = (parent, list.into_iter().filter(|(name, _)| !name.trim().is_empty()).map(|(name, m)| {
                let path = model_path(&name);
                let next = self.models.len() as u32;
                let model = *self.index.entry(path.clone()).or_insert(next);
                if model == next {
                    self.models.push(path);
                }
                // The matrix holds the axes, then the position, in the coordinates of the LOD,
                // which are those of the model less its centre.
                ProxyPlace { model, axes: [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]], at: [m[9] + center[0], m[10] + center[1], m[11] + center[2]] }
            }).collect());
            self.pending.remove(&found.0);
            self.of.insert(found.0, Arc::new(found.1));
            any = true;
        }
        if any {
            self.rev += 1;
        }
        any
    }
}

/// `p` placed by the axes and position of a building, then turned into the instance of a proxy:
/// the images of the proxy model's axes and where its origin goes.
pub fn place(building: &[[f32; 3]; 3], origin: [f32; 3], p: &ProxyPlace) -> ([[f32; 3]; 3], [f32; 3]) {
    let apply = |v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| building[0][k] * v[0] + building[1][k] * v[1] + building[2][k] * v[2]) };
    let axes = [apply(p.axes[0]), apply(p.axes[1]), apply(p.axes[2])];
    let at = apply(p.at);
    (axes, [origin[0] + at[0], origin[1] + at[1], origin[2] + at[2]])
}
