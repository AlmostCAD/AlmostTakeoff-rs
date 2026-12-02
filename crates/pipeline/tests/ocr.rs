//! OCR on made-up PDFs written here: a plan sheet whose title block is live text and whose notes are drawn as strokes
//! (as a plotted SHX font draws them), and a scanned schedule sheet (a picture of a ruled table and its words). The
//! tests named tesseract_ run Tesseract itself (they need it installed: the cloud machine has it); the rest do not.
use almosttakeoff_pipeline::ocr::{needs_ocr, stroke_text, Tesseract};
use almosttakeoff_pipeline::{from_set_read_ocr, read_pdf_ocr};
use almosttakeoff_setread::read_set;

/// Block letters as strokes on a 4 x 6 grid (polylines of grid points).
fn letter(c: char) -> Vec<Vec<(f64, f64)>> {
    let p = |v: &[(f64, f64)]| v.to_vec();
    match c {
        'A' => vec![p(&[(0., 0.), (0., 4.), (2., 6.), (4., 4.), (4., 0.)]), p(&[(0., 3.), (4., 3.)])],
        'C' => vec![p(&[(4., 5.), (3., 6.), (1., 6.), (0., 5.), (0., 1.), (1., 0.), (3., 0.), (4., 1.)])],
        'F' => vec![p(&[(4., 6.), (0., 6.), (0., 0.)]), p(&[(0., 3.), (3., 3.)])],
        'G' => vec![p(&[(4., 5.), (3., 6.), (1., 6.), (0., 5.), (0., 1.), (1., 0.), (3., 0.), (4., 1.), (4., 3.), (2., 3.)])],
        'M' => vec![p(&[(0., 0.), (0., 6.), (2., 3.), (4., 6.), (4., 0.)])],
        'D' => vec![p(&[(0., 0.), (0., 6.), (3., 6.), (4., 5.), (4., 1.), (3., 0.), (0., 0.)])],
        'E' => vec![p(&[(4., 6.), (0., 6.), (0., 0.), (4., 0.)]), p(&[(0., 3.), (3., 3.)])],
        'H' => vec![p(&[(0., 0.), (0., 6.)]), p(&[(4., 0.), (4., 6.)]), p(&[(0., 3.), (4., 3.)])],
        'I' => vec![p(&[(2., 0.), (2., 6.)]), p(&[(1., 6.), (3., 6.)]), p(&[(1., 0.), (3., 0.)])],
        'L' => vec![p(&[(0., 6.), (0., 0.), (4., 0.)])],
        'N' => vec![p(&[(0., 0.), (0., 6.), (4., 0.), (4., 6.)])],
        'O' | '0' => vec![p(&[(1., 0.), (0., 1.), (0., 5.), (1., 6.), (3., 6.), (4., 5.), (4., 1.), (3., 0.), (1., 0.)])],
        'P' => vec![p(&[(0., 0.), (0., 6.), (4., 6.), (4., 3.), (0., 3.)])],
        'R' => vec![p(&[(0., 0.), (0., 6.), (4., 6.), (4., 3.), (0., 3.), (4., 0.)])],
        'S' => vec![p(&[(4., 5.), (3., 6.), (1., 6.), (0., 5.), (0., 4.), (1., 3.), (3., 3.), (4., 2.), (4., 1.), (3., 0.), (1., 0.), (0., 1.)])],
        'T' => vec![p(&[(0., 6.), (4., 6.)]), p(&[(2., 6.), (2., 0.)])],
        'U' => vec![p(&[(0., 6.), (0., 0.), (4., 0.), (4., 6.)])],
        'V' => vec![p(&[(0., 6.), (2., 0.), (4., 6.)])],
        'X' => vec![p(&[(0., 0.), (4., 6.)]), p(&[(0., 6.), (4., 0.)])],
        'Y' => vec![p(&[(0., 6.), (2., 3.), (4., 6.)]), p(&[(2., 3.), (2., 0.)])],
        '1' => vec![p(&[(1., 5.), (2., 6.), (2., 0.)]), p(&[(1., 0.), (3., 0.)])],
        '2' => vec![p(&[(0., 5.), (1., 6.), (3., 6.), (4., 5.), (4., 4.), (0., 0.), (4., 0.)])],
        '5' => vec![p(&[(4., 6.), (0., 6.), (0., 3.), (3., 3.), (4., 2.), (4., 1.), (3., 0.), (0., 0.)])],
        '-' => vec![p(&[(1., 3.), (3., 3.)])],
        _ => vec![],
    }
}

/// Content-stream strokes of `text` from (x, y), letters `h` points high.
fn strokes(text: &str, x: f64, y: f64, h: f64, out: &mut String) {
    let k = h / 6.0;
    let mut cx = x;
    for c in text.chars() {
        for line in letter(c) {
            for (i, (gx, gy)) in line.iter().enumerate() {
                out.push_str(&format!("{:.2} {:.2} {} ", cx + gx * k, y + gy * k, if i == 0 { "m" } else { "l" }));
            }
            out.push_str("S\n");
        }
        cx += 6.5 * k;
    }
}

/// A one-page PDF: its content stream, a picture (gray, w x h, drawn over the whole page) if given, Helvetica as F1.
fn pdf(content: &str, picture: Option<(usize, usize, Vec<u8>)>) -> Vec<u8> {
    let mut objs: Vec<Vec<u8>> = vec![];
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec());
    let xo = if picture.is_some() { " /XObject << /Im1 6 0 R >>" } else { "" };
    objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 1224 792] /Resources << /Font << /F1 5 0 R >>{xo} >> /Contents 4 0 R >>").into_bytes());
    let mut c = content.to_string();
    if picture.is_some() {
        c = format!("q 1224 0 0 792 0 0 cm /Im1 Do Q\n{c}");
    }
    objs.push([format!("<< /Length {} >>\nstream\n", c.len()).into_bytes(), c.into_bytes(), b"\nendstream".to_vec()].concat());
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    if let Some((w, h, px)) = picture {
        objs.push([format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n", px.len()).into_bytes(), px, b"\nendstream".to_vec()].concat());
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = vec![];
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).into_bytes());
    for o in offs {
        out.extend(format!("{o:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).into_bytes());
    out
}

/// A plan sheet: its number and title live (Helvetica), 24 lines of notes drawn as strokes.
fn stroke_sheet() -> Vec<u8> {
    let mut c = String::from("BT /F1 18 Tf 1080 60 Td (M-101) Tj ET\nBT /F1 10 Tf 1000 40 Td (HVAC - FLOOR PLAN) Tj ET\n0.6 w\n");
    for i in 0..24 {
        strokes("SUPPLY AIR DUCT 12X10", 60.0, 700.0 - i as f64 * 22.0, 10.0, &mut c);
    }
    pdf(&c, None)
}

#[test]
fn text_drawn_as_strokes_beside_live_text_needs_ocr() {
    let set = read_set(&stroke_sheet(), None).unwrap();
    let pg = &set.pages[0].pg;
    let (letters, _) = stroke_text(pg);
    assert!(letters >= 300, "the stroke letters stand in rows ({letters})");
    assert_eq!(needs_ocr(pg), Some("lines"));
    assert_eq!(set.pages[0].sheet.number, "M-101", "the title block is live text");
    // and a sheet without OCR says so
    let r = read_pdf_ocr(&stroke_sheet(), None, None).unwrap();
    assert!(r.flags.iter().any(|f| f.contains("need OCR") || f.contains("no OCR reader")), "{:?}", r.flags);
}

#[test]
fn tesseract_reads_stroke_text_and_its_strokes_are_text_not_drawing() {
    let t = Tesseract::find().expect("Tesseract is installed for this test");
    let r = read_pdf_ocr(&stroke_sheet(), None, Some(&t)).unwrap();
    let p = &r.page_models[0];
    let words: Vec<&str> = p.words.iter().map(|w| w.t.as_str()).collect();
    let ducts = words.iter().filter(|w| **w == "DUCT").count();
    let supply = words.iter().filter(|w| **w == "SUPPLY").count();
    assert!(ducts >= 12 && supply >= 12, "the notes read ({ducts} DUCT, {supply} SUPPLY of 24): {:?}", &words[..words.len().min(40)]);
    assert!(p.pg.glyphs.iter().any(|g| g.ocr.is_some()), "OCR's letters are glyphs, each with how sure it was");
    let text = p.pg.segs.iter().filter(|s| s.ocr_text).count();
    assert!(text as f64 >= 0.5 * p.pg.segs.len() as f64, "the words' strokes are text ({text} of {})", p.pg.segs.len());
    assert_eq!(r.sheets[0].sheet.number, "M-101");
    assert_eq!(r.ocr[0].why, "lines");
    assert!(r.flags.iter().any(|f| f.starts_with("OCR read the text of M-101 (text drawn as lines)")), "{:?}", r.flags);
}

/// A scanned schedule: a picture (3 px a point) of a ruled table, its title above, its words drawn into the pixels.
fn scan_sheet() -> Vec<u8> {
    let (w, h, k) = (1224 * 2, 792 * 2, 2.0);
    let mut px = vec![255u8; w * h];
    let mut ink = |x0: f64, y0: f64, x1: f64, y1: f64, t: i64| {
        let n = ((x1 - x0).abs().max((y1 - y0).abs()) * k).ceil() as i64 + 1;
        for i in 0..=n {
            let f = i as f64 / n as f64;
            let (x, y) = (((x0 + (x1 - x0) * f) * k) as i64, (h as f64 - (y0 + (y1 - y0) * f) * k) as i64);
            for dx in 0..t {
                for dy in 0..t {
                    let (xx, yy) = (x + dx, y + dy);
                    if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h {
                        px[yy as usize * w + xx as usize] = 0;
                    }
                }
            }
        }
    };
    let text = |s: &str, x: f64, y: f64, hh: f64, ink: &mut dyn FnMut(f64, f64, f64, f64, i64)| {
        let kk = hh / 6.0;
        let mut cx = x;
        for c in s.chars() {
            for line in letter(c) {
                for seg in line.windows(2) {
                    ink(cx + seg[0].0 * kk, y + seg[0].1 * kk, cx + seg[1].0 * kk, y + seg[1].1 * kk, 3);
                }
            }
            cx += 6.5 * kk;
        }
    };
    text("VAV SCHEDULE", 200.0, 620.0, 14.0, &mut ink);
    let (x0, x1, top) = (200.0, 600.0, 600.0);
    for r in 0..5 {
        let y = top - r as f64 * 30.0;
        ink(x0, y, x1, y, 3);
    }
    for x in [x0, 360.0, x1] {
        ink(x, top, x, top - 120.0, 3);
    }
    for (i, (a, b)) in [("TAG", "CFM"), ("V1", "1200"), ("V2", "1000"), ("V3", "200")].iter().enumerate() {
        let y = top - 22.0 - i as f64 * 30.0;
        text(a, x0 + 10.0, y, 12.0, &mut ink);
        text(b, 370.0, y, 12.0, &mut ink);
    }
    pdf("", Some((w, h, px)))
}

#[test]
fn a_scanned_sheet_needs_ocr_and_its_rules_come_from_its_pixels() {
    let set = read_set(&scan_sheet(), None).unwrap();
    let p = &set.pages[0];
    assert_eq!(needs_ocr(&p.pg), Some("scan"));
    let rules = p.pg.rsegs.as_ref().map(|r| r.len()).unwrap_or(0);
    assert!(rules >= 8, "the table's rules read from the picture ({rules})");
}

#[test]
fn tesseract_reads_a_scanned_schedules_words() {
    let t = Tesseract::find().expect("Tesseract is installed for this test");
    let r = read_pdf_ocr(&scan_sheet(), None, Some(&t)).unwrap();
    let words: Vec<String> = r.page_models[0].words.iter().map(|w| w.t.clone()).collect();
    assert!(words.iter().any(|w| w == "SCHEDULE"), "the title read: {words:?}");
    assert!(words.iter().filter(|w| ["1200", "1000", "200"].contains(&w.as_str())).count() >= 2, "the cells read: {words:?}");
    assert_eq!(r.ocr[0].why, "scan");
    assert!(r.flags.iter().any(|f| f.contains("is a scan")), "{:?}", r.flags);
    // its table, ruled by its pixels and filled by OCR's words, is a schedule of its own (what kind rests on how its
    // title reads: this font's V reads Y now and then)
    let s = r.schedules.iter().find(|s| s.title.ends_with("SCHEDULE")).unwrap_or_else(|| panic!("a schedule: {:?}", r.schedules.iter().map(|s| (&s.kind, &s.title, s.rows.len())).collect::<Vec<_>>()));
    let rows: Vec<String> = s.rows.iter().map(|r| serde_json::to_string(r).unwrap()).collect();
    let cols: Vec<String> = s.columns.iter().map(|c| serde_json::to_string(c).unwrap()).collect();
    assert!(s.rows.len() == 3 && rows.iter().any(|r| r.contains("1200") || r.contains("1000")), "its rows: {rows:?}, its columns {cols:?}");
}



/// Content-stream strokes of `text` running up the page from (x, y) (each letter turned a quarter to the left).
fn strokes_up(text: &str, x: f64, y: f64, h: f64, out: &mut String) {
    let k = h / 6.0;
    let mut cy = y;
    for c in text.chars() {
        for line in letter(c) {
            for (i, (gx, gy)) in line.iter().enumerate() {
                out.push_str(&format!("{:.2} {:.2} {} ", x - gy * k, cy + gx * k, if i == 0 { "m" } else { "l" }));
            }
            out.push_str("S\n");
        }
        cy += 6.5 * k;
    }
}

/// A PDF of several 1224 x 792 pages (their content streams), Helvetica as F1 and, when `type3`, F2: a font whose
/// letters are drawn as strokes (the stroke letters above) but whose character map names characters no text uses
/// (private-use code points): a text layer that does not match the letters drawn.
fn pdf_pages(pages: &[String], type3: bool) -> Vec<u8> {
    let mut objs: Vec<Vec<u8>> = vec![vec![], vec![], b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec()];
    let stream = |dict: &str, data: &[u8]| [format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes(), data.to_vec(), b"\nendstream".to_vec()].concat();
    let mut f2 = String::new();
    if type3 {
        let codes: Vec<u8> = (32u8..=90).collect();
        let mut procs = String::new();
        let mut diffs = String::new();
        let mut cmap = String::new();
        for &c in &codes {
            let mut body = String::from("750 0 d0\n60 w 1 J 1 j\n");
            let k = 700.0 / 6.0;
            for line in letter(c as char) {
                for (i, (gx, gy)) in line.iter().enumerate() {
                    body.push_str(&format!("{:.1} {:.1} {} ", 50.0 + gx * k, gy * k, if i == 0 { "m" } else { "l" }));
                }
                body.push_str("S\n");
            }
            objs.push(stream("", body.as_bytes()));
            procs.push_str(&format!("/g{c} {} 0 R ", objs.len()));
            diffs.push_str(&format!("{c} /g{c} "));
            cmap.push_str(&format!("<{c:02X}> <{:04X}>\n", if c == 32 { 0x20 } else { 0xE000 + c as u32 }));
        }
        let cm = format!("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /Made-Up-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n{} beginbfchar\n{cmap}endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n", codes.len());
        objs.push(stream("", cm.as_bytes()));
        let tu = objs.len();
        objs.push(format!("<< /Type /Font /Subtype /Type3 /FontBBox [0 0 750 750] /FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << {procs}>> /Encoding << /Type /Encoding /Differences [{diffs}] >> /FirstChar 32 /LastChar 90 /Widths [{}] /Resources << >> /ToUnicode {tu} 0 R >>", vec!["750"; codes.len()].join(" ")).into_bytes());
        f2 = format!(" /F2 {} 0 R", objs.len());
    }
    let mut kids = vec![];
    for c in pages {
        objs.push(stream("", c.as_bytes()));
        let content = objs.len();
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 1224 792] /Resources << /Font << /F1 3 0 R{f2} >> >> /Contents {content} 0 R >>").into_bytes());
        kids.push(format!("{} 0 R", objs.len()));
    }
    objs[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objs[1] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes();
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = vec![];
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).into_bytes());
    for o in offs {
        out.extend(format!("{o:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).into_bytes());
    out
}

fn notes(c: &mut String) {
    c.push_str("0.6 w\n");
    for i in 0..24 {
        strokes("SUPPLY AIR DUCT 12X10", 60.0, 700.0 - i as f64 * 22.0, 10.0, c);
    }
}

fn words_of(r: &almosttakeoff_pipeline::SetResult, i: usize) -> Vec<String> {
    r.page_models[i].words.iter().map(|w| w.t.clone()).collect()
}

#[test]
fn tesseract_finds_which_way_up_a_sheet_drawn_turned_reads() {
    // notes running up the page, no text a font names: its text cannot tell its way up, OCR does
    let mut c = String::from("0.6 w\n");
    for i in 0..24 {
        strokes_up("SUPPLY AIR DUCT 12X10", 120.0 + i as f64 * 40.0, 150.0, 10.0, &mut c);
    }
    let bytes = pdf_pages(&[c], false);
    let set = read_set(&bytes, None).unwrap();
    assert_eq!(set.pages[0].text_turn, None, "no text a font names tells its way up");
    let t = Tesseract::find().expect("Tesseract is installed for this test");
    let r = from_set_read_ocr(&bytes, set, Some(&t), None);
    assert_eq!(r.ocr[0].turn, Some(90.0), "{:?}", r.ocr);
    assert_eq!(r.sheets[0].turned, Some(90.0));
    let (w, h) = (r.sheets[0].w, r.sheets[0].h);
    assert!(w < h, "read upright the sheet stands ({w} x {h})");
    let words = words_of(&r, 0);
    assert!(words.iter().filter(|w| *w == "SUPPLY").count() >= 12, "{words:?}");
    assert!(r.flags.iter().any(|f| f.contains("drawn turned on the page (its text running up the page)")), "{:?}", r.flags);
    // the words lie across the sheet read upright, over the notes' strokes
    let p = &r.page_models[0];
    assert!(p.pg.segs.iter().filter(|s| s.ocr_text).count() as f64 >= 0.5 * p.pg.segs.len() as f64);
}

#[test]
fn tesseract_reads_only_the_title_block_of_a_details_sheet() {
    let mut details = String::from("1.2 w\n");
    strokes("M-501", 1090.0, 40.0, 14.0, &mut details);
    strokes("MECHANICAL DETAILS", 990.0, 80.0, 8.0, &mut details);
    notes(&mut details);
    let mut plan = String::from("BT /F1 18 Tf 1080 60 Td (M-101) Tj ET\nBT /F1 10 Tf 1000 40 Td (HVAC - FLOOR PLAN) Tj ET\n");
    notes(&mut plan);
    let bytes = pdf_pages(&[plan, details], false);
    let t = Tesseract::find().expect("Tesseract is installed for this test");
    let r = read_pdf_ocr(&bytes, None, Some(&t)).unwrap();
    assert!(!r.ocr[0].head && r.ocr[0].done, "a plan is read whole: {:?}", r.ocr[0]);
    assert!(r.ocr[1].head && r.ocr[1].done, "{:?}", r.ocr[1]);
    assert_eq!(r.sheets[1].sheet.number, "M-501");
    assert_eq!(r.sheets[1].sheet.kind, "detail");
    assert!(!words_of(&r, 1).iter().any(|w| w == "SUPPLY"), "the rest of it is not read");
    assert!(r.flags.iter().any(|f| f == "OCR read only the title block of M-501 (details): the takeoff does not read that kind of sheet."), "{:?}", r.flags);
    assert!(r.sheets[1].plan_why.starts_with("OCR read its title block alone"), "{}", r.sheets[1].plan_why);
}

/// A plan sheet whose notes are written in a font that draws letters its character map does not name.
fn broken_layer_sheet() -> Vec<u8> {
    let mut c = String::from("BT /F1 18 Tf 1080 60 Td (M-101) Tj ET\nBT /F1 10 Tf 1000 40 Td (HVAC - FLOOR PLAN) Tj ET\n");
    for i in 0..12 {
        c.push_str(&format!("BT /F2 12 Tf 60 {} Td (SUPPLY AIR DUCT 12X10) Tj ET\n", 700 - i * 30));
    }
    pdf_pages(&[c], true)
}

#[test]
fn a_broken_text_layer_is_set_aside_and_said_to_need_ocr() {
    let bytes = broken_layer_sheet();
    let set = read_set(&bytes, None).unwrap();
    let p = &set.pages[0];
    assert!(p.layer_fonts.iter().any(|f| f.broken && f.lines.len() >= 12), "{:?}", p.layer_fonts.iter().map(|f| (&f.name, f.broken, f.lines.len())).collect::<Vec<_>>());
    assert_eq!(needs_ocr(&p.pg), None, "the sheet is no scan and draws no text as lines");
    let r = from_set_read_ocr(&bytes, set, None, None);
    assert!(r.flags.iter().any(|f| f.starts_with("M-101: its text layer does not match the letters drawn (characters that do not belong in text): set aside, it needs OCR")), "{:?}", r.flags);
}

#[test]
fn tesseract_reads_the_places_of_a_broken_text_layer() {
    let bytes = broken_layer_sheet();
    let t = Tesseract::find().expect("Tesseract is installed for this test");
    let r = read_pdf_ocr(&bytes, None, Some(&t)).unwrap();
    assert_eq!(r.ocr.len(), 1, "{:?}", r.ocr);
    assert!(r.ocr[0].why == "broken" && r.ocr[0].done, "{:?}", r.ocr[0]);
    let words = words_of(&r, 0);
    assert!(words.iter().filter(|w| *w == "SUPPLY").count() >= 6, "{words:?}");
    assert!(r.flags.iter().any(|f| f.starts_with("M-101: its text layer does not match the letters drawn (characters that do not belong in text): set aside, its places read by OCR: ")), "{:?}", r.flags);
    assert!(!r.flags.iter().any(|f| f.starts_with("OCR read the text of")), "a layer's places are told with the layer");
}

/// A reader that answers every picture with one sure word and counts what it was asked.
struct Counting(std::cell::Cell<usize>);
impl almosttakeoff_pipeline::ocr::Ocr for Counting {
    fn read(&self, pic: &almosttakeoff_pipeline::ocr::Gray) -> Result<Vec<almosttakeoff_pipeline::ocr::TessWord>, String> {
        self.0.set(self.0.get() + 1);
        let (w, h) = (pic.w as f64, pic.h as f64);
        Ok(vec![almosttakeoff_pipeline::ocr::TessWord { text: "VAV-1".into(), conf: 91.0, bbox: [w * 0.4, h * 0.45, w * 0.6, h * 0.55] }])
    }
}

#[test]
fn what_ocr_read_is_kept_and_not_read_again() {
    let dir = std::env::temp_dir().join(format!("almosttakeoff-ocr-kept-test-{}", std::process::id()));
    let bytes = stroke_sheet();
    let first = Counting(std::cell::Cell::new(0));
    let a = from_set_read_ocr(&bytes, read_set(&bytes, None).unwrap(), Some(&first), Some(&dir));
    assert!(first.0.get() > 0);
    assert!(std::fs::read_dir(&dir).unwrap().count() >= 1, "kept in the folder");
    let again = Counting(std::cell::Cell::new(0));
    let b = from_set_read_ocr(&bytes, read_set(&bytes, None).unwrap(), Some(&again), Some(&dir));
    assert_eq!(again.0.get(), 0, "nothing read again");
    assert_eq!(serde_json::to_string(&a.ocr).unwrap(), serde_json::to_string(&b.ocr).unwrap());
    assert_eq!(words_of(&a, 0), words_of(&b, 0));
    assert!(words_of(&a, 0).iter().any(|w| w == "VAV-1"));
    // another set's bytes are another set's readings
    let other = pdf_pages(&[{ let mut c = String::new(); notes(&mut c); c }], false);
    let third = Counting(std::cell::Cell::new(0));
    from_set_read_ocr(&other, read_set(&other, None).unwrap(), Some(&third), Some(&dir));
    assert!(third.0.get() > 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// OCR asked of a host (the web window: the hub runs Tesseract for it), answered here by Tesseract itself picture by
/// picture: rounds of asking until nothing more is asked. -> the reading, the rounds.
fn read_by_asking(bytes: &[u8], t: &Tesseract) -> (almosttakeoff_pipeline::SetResult, usize) {
    use almosttakeoff_pipeline::ocr::{AskOcr, Ocr};
    let set = read_set(bytes, None).unwrap();
    let mut answers = std::collections::HashMap::new();
    for round in 1..=16 {
        let ask = AskOcr::new(&answers, None);
        let r = from_set_read_ocr(bytes, set.clone(), Some(&ask), None);
        let asked = ask.asked();
        if asked.is_empty() {
            return (r, round);
        }
        for a in asked {
            let words = if a.psm == "7" { t.read_lines(std::slice::from_ref(&a.pic)).unwrap().remove(0) } else { t.read(&a.pic).unwrap() };
            answers.insert(a.key, words);
        }
    }
    panic!("OCR kept asking");
}

#[test]
fn tesseract_asked_by_a_host_reads_as_tesseract_itself_does() {
    let t = Tesseract::find().expect("Tesseract is installed for this test");
    let mut turned = String::from("0.6 w\n");
    for i in 0..24 {
        strokes_up("SUPPLY AIR DUCT 12X10", 120.0 + i as f64 * 40.0, 150.0, 10.0, &mut turned);
    }
    for bytes in [stroke_sheet(), pdf_pages(&[turned], false)] {
        let direct = from_set_read_ocr(&bytes, read_set(&bytes, None).unwrap(), Some(&t), None);
        let (asked, rounds) = read_by_asking(&bytes, &t);
        assert!(rounds >= 2, "the pictures were asked for first, then read ({rounds} rounds)");
        assert_eq!(words_of(&asked, 0), words_of(&direct, 0), "the same words");
        assert_eq!(asked.flags, direct.flags, "the same notes");
        assert_eq!(asked.sheets[0].turned, direct.sheets[0].turned, "the same way up");
    }
}

#[test]
fn a_host_that_cannot_read_leaves_the_sheet_needing_ocr_with_its_words() {
    use almosttakeoff_pipeline::ocr::AskOcr;
    let bytes = stroke_sheet();
    let none = std::collections::HashMap::new();
    let ask = AskOcr::new(&none, Some("the hub has no Tesseract".into()));
    let r = from_set_read_ocr(&bytes, read_set(&bytes, None).unwrap(), Some(&ask), None);
    assert!(ask.asked().is_empty(), "nothing asked once the host said it cannot");
    assert!(r.flags.iter().any(|f| f.contains("the hub has no Tesseract")), "{:?}", r.flags);
}
