//! AlmostTakeoff's review on the new engine (the JS app's ui/model.js, ui/automation.js and automation-answers.js):
//! - `model`: the rows to check from a reading - every schedule's rows, the plan views' air devices, duct runs, dampers,
//!   VAV boxes, legend symbols and rooms, the characters no font names - each with what was read, what can be changed,
//!   and why it needs a look;
//! - `review`: accept, fix (a typed value), leave out, each change one undo step; AI control's accepts badged AI, the
//!   values an AI wrote kept "to check" until the person accepts them; kept beside the set as "<file>.review.json";
//! - `reviewed`: the reading with the review applied (what the takeoff, the CSV and the sends read);
//! - `walk`: Next to Check through the lists, and the row a click on a sheet lands on;
//! - `automation`: the `almosttakeoff` tool's actions (open, state, to_check, row, snapshot, accept, fix, send, export...)
//!   with the folders it may read and write.

pub mod answers;
pub mod ask;
pub mod automation;
pub mod compare;
pub mod layered;
pub mod library;
pub mod model;
pub mod review;
pub mod reviewed;
pub mod snapshot;
pub mod values;
pub mod walk;

pub use automation::{read_file, read_file_plans, read_file_with, Automation, OpenSet, Roots, ACTIONS, READING_WORDS};
pub use model::{build_model, is_glyph_row, Field, FieldType, List, Model, Row, Status};
pub use review::{effective, kept_plans, plans_in, remap_plan_items, review_path, sheet_plans_value, set_item, clear_item, History, Item, Patch, Review};
pub use reviewed::reviewed;
pub use values::{ai_cells, field_error};
pub use walk::{next_to_check, pick_at};
