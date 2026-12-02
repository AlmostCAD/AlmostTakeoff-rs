//! Read a Duct Plan (the classic's readPlanStart / markPlan / unmarkPlan): a box dragged round a plan on a sheet, its
//! name and scale given, and the set read again with it - the box read as one duct plan at that scale, in place of any
//! plan read there before. The plans marked are kept in the review (`sheetPlans`, as the classic keeps them), so Read
//! Again and the next opening read them the same; they are no step of Undo.

use crate::app::TakeoffApp;
use almosttakeoff_model::SheetPlan;

/// The scales a plan marked by hand is read at: an architect's scale of a foot, 1/16" to 1/2" (points per foot).
pub const PLAN_SCALES: [(&str, f64); 7] = [("1/16\" = 1'-0\"", 4.5), ("3/32\" = 1'-0\"", 6.75), ("1/8\" = 1'-0\"", 9.0), ("3/16\" = 1'-0\"", 13.5), ("1/4\" = 1'-0\"", 18.0), ("3/8\" = 1'-0\"", 27.0), ("1/2\" = 1'-0\"", 36.0)];

/// The scale of the list nearest a number of points per foot (the first of two as near).
pub fn nearest_scale(ppf: f64) -> (&'static str, f64) {
    PLAN_SCALES.iter().copied().reduce(|a, b| if (b.1 - ppf).abs() < (a.1 - ppf).abs() { b } else { a }).unwrap_or(PLAN_SCALES[2])
}

/// A plan being marked on sheet `n`: the box being dragged (`start`, `now`: sheet points), then the box and the name
/// and scale being given.
#[derive(Clone, Debug, PartialEq)]
pub struct Marking {
    pub n: usize,
    /// The plan marked there before, being changed (its index on the sheet).
    pub at: Option<usize>,
    pub start: Option<[f64; 2]>,
    pub now: Option<[f64; 2]>,
    /// The box dragged (sheet points): the name and scale are asked.
    pub bx: Option<[f64; 4]>,
    pub title: String,
    pub ppf: f64,
    /// The scale the reading found inside the box ('' none).
    pub read: String,
    pub error: Option<String>,
}

impl TakeoffApp {
    /// The sheet Read a Duct Plan starts on: the one shown when it is a plan sheet, or a plan of it was read or could
    /// have been, else the first sheet whose plan was not read (the sheet list says why), else the one shown.
    pub fn plan_sheet(&self) -> Option<usize> {
        let d = self.doc()?;
        let s = &d.set;
        let cur = s.sheets.iter().find(|x| x.n == d.selected);
        if let Some(c) = cur.filter(|c| !c.plan_why.is_empty() || c.kind == "plan" || s.plans_on(c.n) > 0) {
            return Some(c.n);
        }
        s.sheets.iter().find(|x| !x.plan_why.is_empty()).or(cur).or(s.sheets.first()).map(|x| x.n)
    }

    /// Read a Duct Plan: sheet n (none: the one `plan_sheet` names) shown whole, and the next drag on it draws the box.
    pub fn read_plan_start(&mut self, n: Option<usize>) {
        let Some(n) = n.or_else(|| self.plan_sheet()) else { return };
        if self.doc().is_some_and(|d| d.selected != n) {
            self.select(n);
        }
        if let Some(d) = self.doc_mut() {
            d.picked = None;
            d.fixing = None;
            d.menu = None;
            d.fit_next = true;
            d.marking = Some(Marking { n, at: None, start: None, now: None, bx: None, title: String::new(), ppf: 9.0, read: String::new(), error: None });
        }
    }

    /// The box dragged round a plan on sheet n (`at`: the plan marked there before, changed): its name and scale are
    /// asked, starting at what the reading found inside it - a view titled as a plan, else one with a scale.
    pub fn plan_boxed(&mut self, n: usize, bx: [f64; 4], at: Option<usize>) {
        let Some(d) = self.doc_mut() else { return };
        let s = &d.set;
        let views: Vec<&almosttakeoff_model::View> = s.result.sheets.iter().find(|e| e.n == n).map(|e| e.sheet.views.iter().collect()).unwrap_or_default();
        let tall = bx[3] - bx[1];
        let inside: Vec<&&almosttakeoff_model::View> = views.iter().filter(|v| !v.manual && v.tx >= bx[0] && v.tx <= bx[2] && v.ty >= bx[1] - 0.15 * tall && v.ty <= bx[3]).collect();
        let named = inside.iter().find(|v| almosttakeoff_sheets::titled_as_plan(&v.title)).or_else(|| inside.iter().find(|v| v.pt_per_ft.is_some()));
        let scaled = inside.iter().find(|v| v.pt_per_ft.is_some());
        let old = at.and_then(|i| s.review().plans_on(n).get(i).cloned());
        let sheet_title = s.sheets.iter().find(|x| x.n == n).map(|x| x.title.clone()).unwrap_or_default();
        let title = old.as_ref().map(|o| o.title.clone()).filter(|t| !t.is_empty()).or_else(|| named.map(|v| v.title.clone()).filter(|t| !t.is_empty())).or_else(|| Some(sheet_title).filter(|t| !t.is_empty())).unwrap_or_else(|| "Plan".into());
        let ppf = old.as_ref().map(|o| o.pt_per_ft).or_else(|| scaled.and_then(|v| v.pt_per_ft)).unwrap_or(9.0);
        let read = scaled.map(|v| v.scale.clone()).unwrap_or_default();
        let bx = old.as_ref().map(|o| o.bx).unwrap_or(bx);
        d.marking = Some(Marking { n, at, start: None, now: None, bx: Some(bx), title, ppf: nearest_scale(ppf).1, read, error: None });
    }

    /// The plan marked `at` on sheet n, its name and scale asked again (its box kept).
    pub fn change_plan(&mut self, n: usize, at: usize) {
        let Some(bx) = self.doc().and_then(|d| d.set.review().plans_on(n).get(at).map(|p| p.bx)) else { return };
        self.plan_boxed(n, bx, Some(at));
    }

    /// The plan being marked, named and scaled: kept in the review and the set read again with it.
    pub fn mark_plan(&mut self) -> Result<(), String> {
        let m = self.doc().and_then(|d| d.marking.clone()).ok_or("No plan is being marked.")?;
        let bx = m.bx.ok_or("Drag a box around the duct plan first.")?;
        let title = m.title.trim().to_string();
        if title.is_empty() {
            return Err("Give the plan a name".into());
        }
        let (scale, ppf) = nearest_scale(m.ppf);
        let d = self.doc().ok_or("No set is shown.")?;
        let mut list = d.set.review().plans_on(m.n);
        let round = |v: f64| (v * 100.0).round() / 100.0;
        let entry = SheetPlan { bx: bx.map(round), pt_per_ft: ppf, scale: scale.into(), title: title.clone(), t: crate::app::now_text() };
        match m.at.filter(|i| *i < list.len()) {
            Some(i) => list[i] = entry,
            None => list.push(entry),
        }
        let number = d.set.sheets.iter().find(|s| s.n == m.n).map(|s| s.number.clone()).unwrap_or_else(|| format!("p. {}", m.n));
        self.set_sheet_plans(m.n, list, format!("{title} on {number} read as a duct plan at {scale}"));
        Ok(())
    }

    /// The plan marked `at` on sheet n taken away: the sheet is read as the engine reads it.
    pub fn unmark_plan(&mut self, n: usize, at: usize) {
        let Some(d) = self.doc() else { return };
        let mut list = d.set.review().plans_on(n);
        if at >= list.len() {
            return;
        }
        let gone = list.remove(at);
        let number = d.set.sheets.iter().find(|s| s.n == n).map(|s| s.number.clone()).unwrap_or_else(|| format!("p. {n}"));
        self.set_sheet_plans(n, list, format!("{} on {number} is no longer read as you marked it", gone.title));
    }

    /// The plans marked on sheet n set, kept (no step of Undo), and the set read again with them.
    fn set_sheet_plans(&mut self, n: usize, list: Vec<SheetPlan>, lead: String) {
        let Some(d) = self.doc_mut() else { return };
        d.marking = None;
        let next = d.set.review().with_plans_on(n, list);
        d.set.history.keep("sheetPlans", next.extra.get("sheetPlans").cloned());
        d.set.save_review();
        self.note = Some(lead);
        self.read_again();
    }
}
