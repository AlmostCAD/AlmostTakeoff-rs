//! Compare With Earlier Set in the window (the classic's compareDialog, #showChanges and exportChanges): an earlier
//! set of the job picked and read, compared with the set shown (the review crate's `compare`), what changed listed as
//! the Changes list - each change outlined on the revision's sheet and to check until accepted -, kept with the set
//! through Read Again, and Export Changes CSV.

use crate::app::TakeoffApp;
use almosttakeoff_review::compare::{changes_csv, changes_list, compare_sets, Change, Counts};

/// The changes since an earlier set: its file's name, the changes, how many of each kind.
#[derive(Clone, Debug, Default)]
pub struct Compared {
    pub file: String,
    pub changes: Vec<Change>,
    pub counts: Counts,
}

impl Compared {
    /// What the compare found, in a few words ("Since Set.pdf: 3 new, 1 gone, 1 resized").
    pub fn said(&self) -> String {
        if self.changes.is_empty() {
            return format!("Nothing changed since {}", self.file);
        }
        let c = &self.counts;
        let parts: Vec<String> = [(c.added, "new"), (c.removed, "gone"), (c.resized, "resized"), (c.changed, "changed"), (c.moved, "moved")].iter().filter(|(n, _)| *n > 0).map(|(n, w)| format!("{n} {w}")).collect();
        format!("Since {}: {}", self.file, parts.join(", "))
    }

    /// The changes as a CSV (with the mark Excel reads its characters by).
    pub fn csv(&self) -> String {
        format!("\u{feff}{}", changes_csv(&self.changes))
    }
}

/// Asks a host to pick the earlier set (the web: `almosttakeoff:pick {for: "compare"}`; the host answers with `compare`).
pub type CompareHook = Box<dyn FnMut()>;

impl TakeoffApp {
    /// Compare With Earlier Set: the earlier set picked (the window's Open dialog, else the host's), read and compared.
    pub fn compare_dialog(&mut self) {
        if self.doc().is_none() || self.reading().is_some() {
            return;
        }
        if let Some(path) = self.pick_path() {
            let name = crate::set::file_name_of(&path);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let _ = self.compare_bytes(&name, &bytes);
                }
                Err(e) => self.note = Some(format!("{name} could not be compared: the file could not be read: {e}")),
            }
        } else if let Some(ask) = self.compare_hook.as_mut() {
            ask();
        }
    }

    /// The earlier set's bytes read and compared with the set shown: the Changes list shown. -> what it found, in words.
    pub fn compare_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        if almosttakeoff_modelread::is_model_file(name) {
            let e = "Compare a drawing set with an earlier drawing set: a building model has no sheets to compare".to_string();
            self.note = Some(e.clone());
            return Err(e);
        }
        let d = self.doc().ok_or("No set is shown.")?;
        let lib = self.reading_library().map(|l| l as &dyn almosttakeoff_fonts::GlyphLib);
        let earlier = almosttakeoff_takeoff::read_set_bytes(bytes, lib).map(almosttakeoff_pipeline::from_set_read).map_err(|e| {
            let e = format!("{name} could not be compared: {e}");
            e
        });
        let earlier = match earlier {
            Ok(r) => r,
            Err(e) => {
                self.note = Some(e.clone());
                return Err(e);
            }
        };
        let (changes, counts) = compare_sets(&earlier, &d.set.result);
        let compared = Compared { file: name.to_string(), changes, counts };
        let said = compared.said();
        if let Some(d) = self.doc_mut() {
            d.set.model.put_list(changes_list(&compared.changes, &compared.file));
            d.set.changes = Some(compared);
            d.list = Some("changes".into());
            d.picked = None;
            d.fixing = None;
        }
        self.note = Some(said.clone());
        Ok(said)
    }
}
