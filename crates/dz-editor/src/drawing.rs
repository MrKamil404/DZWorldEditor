//! Undo and Redo while a road, line or shape is being drawn. The points clicked so far are not
//! part of the map yet, so they are not in its history: Undo takes back the last of them, and
//! only once none are left does it go on with the changes of the map. Every way to undo (the
//! keys, the toolbar, the menu, the list of commands) goes through `App::undo`, which asks here.
use crate::app::{App, LineAction, Mode, ShapeTool};
use crate::i18n::t;
use crate::road_draw::RoadDraw;
use dayz_road_tool::geometry::Port;
use dayz_road_tool::roads::PlacedPart;

/// What is drawn so far.
#[derive(Clone, Debug)]
pub enum Drawn {
    Line(Vec<[f32; 2]>),
    /// The points of a shape and their heights, when it does not cling to the ground.
    Shape(Vec<[f32; 2]>, Vec<f32>),
    /// A road laid piece by piece: its start, where the next piece joins on, and its pieces.
    Parts(Option<[f32; 2]>, Option<Port>, Vec<PlacedPart>),
}

impl Drawn {
    fn is_empty(&self) -> bool {
        match self {
            Drawn::Line(p) | Drawn::Shape(p, _) => p.is_empty(),
            Drawn::Parts(start, open, _) => start.is_none() && open.is_none(),
        }
    }

    fn same(&self, other: &Drawn) -> bool {
        match (self, other) {
            (Drawn::Line(a), Drawn::Line(b)) | (Drawn::Shape(a, _), Drawn::Shape(b, _)) => a == b,
            (Drawn::Parts(s, o, a), Drawn::Parts(z, q, b)) => {
                s == z && o.map(|o| (o.p, o.outward)) == q.map(|q| (q.p, q.outward)) && crate::road_draw::stamp(a) == crate::road_draw::stamp(b)
            }
            _ => false,
        }
    }
}

/// What Undo took back while drawing, for Redo.
#[derive(Default)]
pub struct Taken {
    steps: Vec<Drawn>,
    /// The drawing as Undo left it, and the revision of the map then. Once either is
    /// different, something else was done and the steps no longer fit.
    left: Option<(Drawn, u64)>,
}

impl Taken {
    fn fits(&self, now: &Drawn, revision: u64) -> bool {
        self.left.as_ref().is_some_and(|(d, r)| *r == revision && d.same(now))
    }
    fn undone(&mut self, before: Drawn, now: Drawn, revision: u64) {
        if !self.fits(&before, revision) { self.steps.clear(); }
        self.steps.push(before);
        self.left = Some((now, revision));
    }
    fn redone(&mut self, now: &Drawn, revision: u64) -> Option<Drawn> {
        if !self.fits(now, revision) { return None; }
        let step = self.steps.pop()?;
        self.left = Some((step.clone(), revision));
        Some(step)
    }
}

/// What the tool in use has drawn; None when it is not a tool that draws.
fn current(app: &App) -> Option<Drawn> {
    match app.mode {
        Mode::Shapes if app.shape.tool != ShapeTool::Edit => Some(Drawn::Shape(app.shape.points.clone(), app.shape.draw_heights.clone())),
        Mode::Lines => match app.line.action {
            LineAction::Edit => None,
            // Generated roads are always drawn with points, whatever classic roads are laid with.
            LineAction::Road if app.line.draw == RoadDraw::Parts && !crate::road_net_ui::active(app) => {
                let d = &app.road_parts;
                // Pieces taken from a finished route are not a new drawing.
                d.target.is_none().then(|| Drawn::Parts(d.start, d.open, d.parts.clone()))
            }
            LineAction::Road | LineAction::Fence | LineAction::Plain => Some(Drawn::Line(app.line.points.clone())),
        },
        _ => None,
    }
}

fn revision(app: &App) -> u64 {
    app.doc.as_ref().map_or(0, |d| d.history.revision)
}

/// Forgets what was taken back once something else was drawn or changed. Called every frame.
pub fn keep_up(app: &mut App) {
    if app.drawn_taken.left.is_none() { return; }
    let fits = current(app).is_some_and(|now| app.drawn_taken.fits(&now, revision(app)));
    if !fits { app.drawn_taken = Taken::default(); }
}

/// Takes back the last point drawn, or the last piece laid. False when nothing is being drawn.
pub fn undo(app: &mut App) -> bool {
    let Some(before) = current(app).filter(|d| !d.is_empty()) else { return false };
    match &before {
        Drawn::Line(_) => {
            app.line.points.pop();
            app.live.sync(app.line.points.len());
        }
        Drawn::Shape(..) => {
            app.shape.points.pop();
            app.shape.draw_heights.truncate(app.shape.points.len());
        }
        Drawn::Parts(..) => crate::road_draw::parts_back(app),
    }
    if let Some(now) = current(app) {
        let revision = revision(app);
        app.drawn_taken.undone(before, now, revision);
    }
    true
}

/// Puts back what Undo took last. True also when there is nothing to put back but something is
/// being drawn: Redo then leaves the map alone.
pub fn redo(app: &mut App) -> bool {
    let Some(now) = current(app) else { return false };
    let revision = revision(app);
    let Some(step) = app.drawn_taken.redone(&now, revision) else { return !now.is_empty() };
    match step {
        Drawn::Line(points) => {
            app.live.points_back(points.len());
            app.line.points = points;
        }
        Drawn::Shape(points, heights) => (app.shape.points, app.shape.draw_heights) = (points, heights),
        Drawn::Parts(start, open, parts) => {
            let d = &mut app.road_parts;
            (d.start, d.open, d.parts) = (start, open, parts);
        }
    }
    true
}

fn step_name(app: &App) -> String {
    let parts = matches!(current(app), Some(Drawn::Parts(_, _, p)) if !p.is_empty());
    t(if parts { "Last piece" } else { "Last point" })
}

/// What Undo and Redo would do now, by name; None when there is nothing to do.
pub fn labels(app: &App) -> (Option<String>, Option<String>) {
    let history = app.doc.as_ref().map(|d| &d.history);
    let now = current(app);
    let drawing = now.as_ref().is_some_and(|d| !d.is_empty());
    let again = now.is_some_and(|d| !app.drawn_taken.steps.is_empty() && app.drawn_taken.fits(&d, revision(app)));
    let undo = if drawing { Some(step_name(app)) } else { history.and_then(|h| h.undo_label()).map(str::to_string) };
    let redo = if again { Some(step_name(app)) } else if drawing { None } else { history.and_then(|h| h.redo_label()).map(str::to_string) };
    (undo, redo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize) -> Drawn {
        Drawn::Line((0..n).map(|i| [i as f32, 0.0]).collect())
    }

    #[test]
    fn points_taken_back_return_in_order() {
        let mut taken = Taken::default();
        taken.undone(line(3), line(2), 7);
        taken.undone(line(2), line(1), 7);
        assert!(taken.redone(&line(1), 7).unwrap().same(&line(2)));
        assert!(taken.redone(&line(2), 7).unwrap().same(&line(3)));
        assert!(taken.redone(&line(3), 7).is_none());
    }

    #[test]
    fn a_new_point_or_a_change_of_the_map_ends_redo() {
        let mut taken = Taken::default();
        taken.undone(line(3), line(2), 7);
        let other = Drawn::Line(vec![[0.0, 0.0], [1.0, 0.0], [9.0, 9.0]]);
        assert!(taken.redone(&other, 7).is_none());
        assert!(taken.redone(&line(2), 8).is_none());
        assert!(taken.redone(&Drawn::Shape(vec![[0.0, 0.0], [1.0, 0.0]], Vec::new()), 7).is_none());
        // Undo after the new point starts over: the old points do not come back behind it.
        taken.undone(other.clone(), line(2), 7);
        assert!(taken.redone(&line(2), 7).unwrap().same(&other));
        assert!(taken.redone(&other, 7).is_none());
    }
}
