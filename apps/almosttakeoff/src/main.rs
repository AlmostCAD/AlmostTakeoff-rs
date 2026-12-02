//! AlmostTakeoff's window. `almosttakeoff [drawing set]` opens the set (a PDF, or a DXF drawing) as the window starts.

#![windows_subsystem = "windows"]

use almosttakeoff_ui::{default_data_dir, install, TakeoffApp, APP_ID, TITLE};
use std::path::PathBuf;
use std::sync::Arc;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let viewport = eframe::egui::ViewportBuilder::default().with_title(TITLE).with_app_id(APP_ID).with_inner_size([1400.0, 900.0]).with_min_inner_size([820.0, 520.0]);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            install(&cc.egui_ctx, Arc::new(craft::window::system::SystemWindows))?;
            let mut app = TakeoffApp::new(&cc.egui_ctx, default_data_dir());
            app.set_picker(Box::new(|| rfd::FileDialog::new().set_title("Open a drawing set or a building model").add_filter("Drawing sets and building models", &["pdf", "dxf", "ifc"]).add_filter("Drawing sets", &["pdf", "dxf"]).add_filter("Building models (IFC)", &["ifc"]).pick_file()));
            app.set_saver(Box::new(|title, folder, name, ext| {
                let mut d = rfd::FileDialog::new().set_title(title).set_file_name(name).add_filter(ext.to_uppercase(), &[ext]);
                if let Some(f) = folder {
                    d = d.set_directory(f);
                }
                d.save_file()
            }));
            if let Some(p) = path {
                app.open_path(p);
            }
            Ok(Box::new(app))
        }),
    )
}
