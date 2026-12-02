//! How long a full read of each made-up fixture set takes (the best of four, milliseconds): the reading layer, the
//! legend, every plan view, the flags.
//!
//!   cargo run -p almosttakeoff-pipeline --example read-times

use std::time::Instant;

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/pdf");
    for s in ["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered"] {
        let bytes = std::fs::read(root.join(format!("{s}.pdf"))).unwrap();
        let mut best = f64::INFINITY;
        for _ in 0..4 {
            let t0 = Instant::now();
            let r = almosttakeoff_pipeline::read_pdf(&bytes, None).unwrap();
            best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
            std::hint::black_box(r);
        }
        println!("{s}\t{best:.1}");
    }
}
