//! A dashed line keeps its dashes as drawn: the made-up rule sets draw ducts passing under and pipes with their own
//! patterns (tools/rules-fixtures.py: 3 on 2, 8 on 4, 7 on 3, in points); every path read as dashed carries its
//! pattern, every solid one none (the sheet drawn from its own lines draws them so).
use almosttakeoff_pdfread::PdfSet;
use std::collections::BTreeSet;
use std::path::PathBuf;

#[test]
fn dashed_lines_keep_their_dashes_as_drawn() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let sets = std::fs::read_to_string(root.join("fixtures/rule-sets.txt")).unwrap();
    let mut seen = BTreeSet::new();
    let (mut dashed, mut solid) = (0, 0);
    for name in sets.split_whitespace() {
        let bytes = std::fs::read(root.join(format!("pdf/{name}.pdf"))).unwrap();
        let mut set = PdfSet::open(&bytes).unwrap();
        for n in 1..=set.pdf.page_count() {
            let Some((pg, _)) = set.read_page(n) else { continue };
            for p in &pg.paths {
                assert_eq!(p.dash, !p.pat.is_empty(), "{name} p{n}: a dashed path has its pattern, a solid one none ({:?})", p.pat);
                if p.dash {
                    dashed += 1;
                    seen.insert(p.pat.iter().map(|d| format!("{d:.2}")).collect::<Vec<_>>().join(" "));
                } else {
                    solid += 1;
                }
            }
        }
    }
    for want in ["3.00 2.00", "8.00 4.00", "7.00 3.00"] {
        assert!(seen.contains(want), "the pattern {want} as drawn (seen: {seen:?})");
    }
    assert!(dashed > 3 && solid > 100, "{dashed} dashed, {solid} solid");
}
