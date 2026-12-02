//! A sheet drawn turned on its page: the made-up sample set with every page's drawing turned a quarter onto an upright
//! page (made here, no new drawing). The reading reads it upright; the window draws the page as it is, and the duct
//! runs read on it must land on the ducts drawn there.

use crate::{copy, scratch};
use almosttakeoff_ui::render::draw_page;
use almosttakeoff_ui::set::Loaded;
use std::path::{Path, PathBuf};

/// The sample set with each page's drawing turned a quarter counter-clockwise onto a page as tall as it was wide.
pub(crate) fn turned_set(dir: &Path) -> PathBuf {
    let src = copy("pdf/sample-set.pdf", dir);
    let mut doc = lopdf::Document::load(&src).unwrap();
    for (_, id) in doc.get_pages() {
        let (w, h) = (2448.0_f32, 1584.0_f32);
        let mut content = format!("q 0 1 -1 0 {h} 0 cm\n").into_bytes();
        content.extend(doc.get_page_content(id));
        content.extend(b"\nQ\n");
        doc.change_page_content(id, content).unwrap();
        let page = doc.get_object_mut(id).unwrap().as_dict_mut().unwrap();
        page.set("MediaBox", vec![0.into(), 0.into(), lopdf::Object::Real(h), lopdf::Object::Real(w)]);
        page.remove(b"CropBox");
        page.remove(b"Rotate");
    }
    let out = dir.join("sample-set-turned.pdf");
    doc.save(&out).unwrap();
    out
}

/// Whether a dark pixel is within `r` pixels of (x, y).
fn ink_near(rgba: &[u8], size: [usize; 2], x: f64, y: f64, r: i64) -> bool {
    let (cx, cy) = (x.round() as i64, y.round() as i64);
    for dy in -r..=r {
        for dx in -r..=r {
            let (px, py) = (cx + dx, cy + dy);
            if px < 0 || py < 0 || px >= size[0] as i64 || py >= size[1] as i64 {
                continue;
            }
            let i = (py as usize * size[0] + px as usize) * 4;
            if rgba[i] < 150 && rgba[i + 1] < 150 && rgba[i + 2] < 150 {
                return true;
            }
        }
    }
    false
}

#[test]
fn runs_on_a_turned_sheet_land_on_their_ducts() {
    let dir = scratch("turned");
    let path = turned_set(&dir);
    let set = Loaded::read_path(&path, None, &mut |_, _| {}).unwrap();
    let plan = set.sheets.iter().find(|s| s.number == "M-101").expect("the plan read upright from its turned page");
    assert!(plan.turned != 0.0, "found drawn turned");
    assert!(plan.height() > plan.width(), "the page as drawn is upright: {:?}", plan.page);
    let runs = set.runs_on(plan.n);
    assert!(runs.len() >= 5, "its runs read");
    let pdf = hayro::hayro_syntax::Pdf::new(set.pdf.as_ref().clone()).unwrap();
    let px = draw_page(&pdf, plan.n, 1.0).unwrap();
    let (mut on, mut raw_on, mut all) = (0, 0, 0);
    for (row, ..) in &runs {
        let line = row.line.as_ref().unwrap();
        for w in line.windows(2) {
            for t in [0.25, 0.5, 0.75] {
                let p = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                let q = plan.on_page(p);
                all += 1;
                if ink_near(&px.rgba, px.size, q[0] - plan.page[0], plan.page[3] - q[1], 9) {
                    on += 1;
                }
                // the same point not put through the page's frame (as the overlay was drawn before)
                if ink_near(&px.rgba, px.size, p[0] - plan.page[0], plan.page[3] - p[1], 9) {
                    raw_on += 1;
                }
            }
        }
    }
    assert!(on * 10 >= all * 9, "{on} of {all} points of the runs on the drawn ducts");
    assert!(raw_on * 2 < all, "unturned they would miss: {raw_on} of {all}");
}
