//! The AlmostTakeoff window on the craft framework: Home with the recent sets, a tab per drawing set open (a PDF or a
//! DXF), each sheet drawn with the duct runs read on it, its schedules as tables, the rows the reading flagged to
//! Accept, Fix or Leave out (kept beside the set), and the exports for AlmostCAD, as CSV and as JSON; and a tab per
//! building model open (an IFC file, or a Revit file through the hub's reader): its levels' takeoffs.

pub mod app;
pub mod ask_view;
pub mod camera;
pub mod compare_view;
pub mod control;
pub mod labels;
pub mod layers_view;
pub mod layouts_view;
pub mod model_view;
pub mod models;
pub mod plans;
pub mod render;
pub mod set;
pub mod sets_view;
pub mod shell;
pub mod units;
pub mod view;

pub use app::{default_data_dir, install, ControlCall, Doc, DirtyHook, ExportHook, OcrHook, OpenHook, SendHook, Picker, Saver, TakeoffApp, APP_ID, TITLE};
pub use set::Export;
