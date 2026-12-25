//! Lists the models the settlement generator uses that are missing on the work drive, and how the
//! fronts of its joined city houses line up.
use dz_core::model_info::ModelDb;
use dz_core::town::{data, TownGen, TownRegion, TownSize};

fn main() {
    let db = ModelDb::new("P:\\");
    let mut all: std::collections::BTreeSet<String> = data::all().map(str::to_string).collect();
    for region in [TownRegion::Chernarus, TownRegion::Livonia, TownRegion::Sakhal] {
        for size in [TownSize::Hamlet, TownSize::Village, TownSize::SmallTown, TownSize::City] {
            let g = TownGen::preset(region, size);
            all.extend(g.buildings.iter().map(|b| b.model.clone()));
            all.extend(g.plots.fences.iter().flat_map(|f| [f.model.clone(), f.gate.clone()]));
            all.extend([g.street_side.pole.clone(), g.street_side.pole_lamp.clone(), g.street_side.lamp.clone()]);
        }
    }
    all.remove("");
    let missing: Vec<&String> = all.iter().filter(|p| !db.get(&p.to_ascii_lowercase()).known).collect();
    println!("{} models, missing: {missing:?}", all.len());
    for p in &all {
        if let Some(t) = data::terrace(p) {
            let i = db.get(&p.to_ascii_lowercase());
            println!("{:<18} x {:>6.2}..{:<6.2} z {:>6.2}..{:<6.2} east {:.2} west {:.2} north {:.2} front at {:.2} fronts {:?}", data::stem(p), i.min[0], i.max[0], i.min[2], i.max[2], t.east, t.west, t.north, t.north - i.center[2] + i.min[2], data::fronts(p));
        }
    }
}
