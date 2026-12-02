//! Pictures of the window, drawn offscreen (wgpu): `ALMOSTTAKEOFF_SHOT_DIR=<folder> cargo test -p almosttakeoff-ui
//! --test it shot -- --ignored` writes takeoff-app-<sheet>.png there. Without a GPU adapter it says so and draws none.

use std::io::Write as _;

/// RGBA pixels as a PNG (stored deflate blocks: no compressor needed).
fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for row in rgba.chunks(w as usize * 4) {
        raw.push(0);
        raw.extend(row);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, blk) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend((blk.len() as u16).to_le_bytes());
        z.extend((!(blk.len() as u16)).to_le_bytes());
        z.extend(*blk);
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn save(h: &mut egui_kittest::Harness<'static, almosttakeoff_ui::TakeoffApp>, dir: &std::ffi::OsStr, name: &str) -> bool {
    match h.render() {
        Ok(img) => {
            let (w, hh) = (img.width(), img.height());
            let path = std::path::Path::new(dir).join(format!("takeoff-r4-{name}.png"));
            std::fs::File::create(&path).and_then(|mut f| f.write_all(&png(w, hh, img.as_raw()))).expect("the picture written");
            eprintln!("wrote {}", path.display());
            true
        }
        Err(e) => {
            eprintln!("no picture drawn: {e}");
            false
        }
    }
}

#[test]
#[ignore = "draws with a GPU adapter: run with ALMOSTTAKEOFF_SHOT_DIR set"]
fn shot_of_the_shell_a_schedule_and_a_turned_sheet() {
    let Some(out) = std::env::var_os("ALMOSTTAKEOFF_SHOT_DIR") else {
        eprintln!("ALMOSTTAKEOFF_SHOT_DIR is not set: no picture drawn");
        return;
    };
    let dir = crate::scratch("shots");
    let path = crate::copy("pdf/sample-set.pdf", &dir);
    let mut w = crate::window_at(&path, &dir, true);
    crate::pick_sheet(&mut w.h, "M-101");
    if !save(&mut w.h, &out, "shell") {
        return;
    }
    crate::pick_sheet(&mut w.h, "M-601");
    // the schedules scrolled sideways under the pointer
    w.h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(1300.0, 200.0)));
    w.h.run_steps(1);
    w.h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(-400.0, 0.0), modifiers: egui::Modifiers::SHIFT, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
    w.h.run_steps(6);
    save(&mut w.h, &out, "schedule");
    let turned = crate::turned::turned_set(&dir);
    w.h.state_mut().open_path(turned);
    crate::settle(&mut w.h);
    crate::pick_sheet(&mut w.h, "M-101");
    save(&mut w.h, &out, "turned");
}

