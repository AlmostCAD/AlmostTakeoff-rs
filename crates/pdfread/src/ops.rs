//! The page's operator list as pdf.js builds it for its canvas (what the JS engine's reader walks): one op per drawing
//! operator, paths gathered into one `constructPath` with their points as 32-bit floats, colours as '#rrggbb', text as
//! glyphs, forms between begin / end, and pdf.js's queue optimizer applied (a `q cm path Q` folded into the path, runs
//! of pictures grouped - the groups the JS reader does not draw), so the reading here walks the very list the JS one
//! walks.

use crate::raster::ImgRef;
use std::sync::Arc;

/// A path's pieces (pdf.js DrawOPS), points as pdf.js keeps them (Float32Array).
#[derive(Clone, Debug, PartialEq)]
pub enum PathEl {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    CurveTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// How a path is painted (the operator that ends it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Stroke,
    CloseStroke,
    Fill,
    EoFill,
    FillStroke,
    EoFillStroke,
    CloseFillStroke,
    CloseEoFillStroke,
    EndPath,
}

impl Paint {
    /// The JS reader's paint: 's' stroke, 'f' fill, 'b' both; None for a clip or an empty path.
    pub fn js(self) -> Option<&'static str> {
        match self {
            Paint::Stroke | Paint::CloseStroke => Some("s"),
            Paint::Fill | Paint::EoFill => Some("f"),
            Paint::FillStroke | Paint::EoFillStroke | Paint::CloseFillStroke | Paint::CloseEoFillStroke => Some("b"),
            Paint::EndPath => None,
        }
    }
    fn strokes(self) -> bool {
        matches!(self, Paint::Stroke | Paint::CloseStroke | Paint::FillStroke | Paint::EoFillStroke | Paint::CloseFillStroke | Paint::CloseEoFillStroke)
    }
}

/// A glyph or a TJ number in a shown text.
#[derive(Clone, Debug, PartialEq)]
pub enum TextItem {
    Adjust(f64),
    Glyph { code: u32, unicode: String, width: f64, is_space: bool },
}

/// An ExtGState entry the reader keeps.
#[derive(Clone, Debug, PartialEq)]
pub enum GsEntry {
    LineWidth(f64),
    Dash(Vec<f64>),
    Font(String, f64),
    Other,
}

/// One operator of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Save,
    Restore,
    Transform([f64; 6]),
    FormBegin(Option<[f64; 6]>),
    FormEnd,
    BeginGroup,
    EndGroup,
    SetLineWidth(f64),
    /// The dash pattern: its dashes and gaps in the user space of the time (none: solid).
    SetDash(Vec<f64>),
    StrokeRgb(String),
    FillRgb(String),
    SetGState(Vec<GsEntry>),
    ConstructPath { paint: Paint, data: Option<Vec<PathEl>> },
    BeginText,
    EndText,
    SetFont(String, f64),
    SetTextMatrix([f64; 6]),
    MoveText(f64, f64),
    SetLeadingMoveText(f64, f64),
    SetLeading(f64),
    NextLine,
    SetCharSpacing(f64),
    SetWordSpacing(f64),
    SetHScale(f64),
    SetTextRise(f64),
    SetTextRenderingMode(f64),
    ShowText(Vec<TextItem>),
    /// BDC: the optional-content id for /OC (Some(None) when it names none), None for another tag.
    BeginMarkedContentProps(Option<Option<String>>),
    BeginMarkedContent,
    EndMarkedContent,
    /// An image XObject (or a big inline one): its id and size.
    PaintImage { id: String, w: f64, h: f64, src: Arc<ImgRef> },
    PaintInlineImage { src: Arc<ImgRef> },
    /// An image mask; `ident` is the same for the same picture drawn again.
    PaintImageMask { ident: usize, src: Arc<ImgRef> },
    /// A group of pictures pdf.js's optimizer made (the JS reader draws none of them).
    ImageGroup,
    Dependency(String),
    /// Any other operator pdf.js keeps in its list (line caps, shadings, ...).
    Other(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Code {
    Save,
    Restore,
    Transform,
    ConstructPath,
    PaintInlineImage,
    PaintImageMask,
    PaintImage,
    BeginText,
    SetFont,
    SetTextMatrix,
    ShowText,
    EndText,
    Other,
}

fn code(op: &Op) -> Code {
    match op {
        Op::Save => Code::Save,
        Op::Restore => Code::Restore,
        Op::Transform(_) => Code::Transform,
        Op::ConstructPath { .. } => Code::ConstructPath,
        Op::PaintInlineImage { .. } => Code::PaintInlineImage,
        Op::PaintImageMask { .. } => Code::PaintImageMask,
        Op::PaintImage { .. } => Code::PaintImage,
        Op::BeginText => Code::BeginText,
        Op::SetFont(..) => Code::SetFont,
        Op::SetTextMatrix(_) => Code::SetTextMatrix,
        Op::ShowText(_) => Code::ShowText,
        Op::EndText => Code::EndText,
        _ => Code::Other,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pat {
    InlineGroup,
    MaskGroup,
    ImageRepeat,
    TextGroup,
    PathFold,
}

const PATTERNS: [(Pat, &[Code]); 5] = [
    (Pat::InlineGroup, &[Code::Save, Code::Transform, Code::PaintInlineImage, Code::Restore]),
    (Pat::MaskGroup, &[Code::Save, Code::Transform, Code::PaintImageMask, Code::Restore]),
    (Pat::ImageRepeat, &[Code::Save, Code::Transform, Code::PaintImage, Code::Restore]),
    (Pat::TextGroup, &[Code::BeginText, Code::SetFont, Code::SetTextMatrix, Code::ShowText, Code::EndText]),
    (Pat::PathFold, &[Code::Save, Code::Transform, Code::ConstructPath, Code::Restore]),
];

/// Where the trie walk stands after a prefix: a whole pattern, a prefix of one, or nothing.
enum Node {
    Full(Pat),
    Part,
    None,
}
fn node(prefix: &[Code]) -> Node {
    for (p, codes) in PATTERNS {
        if codes == prefix {
            return Node::Full(p);
        }
    }
    if PATTERNS.iter().any(|(_, c)| c.len() > prefix.len() && &c[..prefix.len()] == prefix) { Node::Part } else { Node::None }
}

fn transform_of(op: &Op) -> [f64; 6] {
    match op {
        Op::Transform(m) => *m,
        _ => [f64::NAN; 6],
    }
}

/// pdf.js QueueOptimizer over a whole list (it runs as ops are pushed; the same over the list at once, then flush).
pub fn optimize(ops: &mut Vec<Op>) {
    let mut i = 0usize;
    let mut state: Option<Vec<Code>> = None;
    let mut matched: Option<(Pat, usize)> = None; // the pattern and iCurr
    loop {
        while i < ops.len() {
            if let Some((pat, cur)) = matched {
                if iterate(pat, ops, cur, i) {
                    i += 1;
                    continue;
                }
                i = process(pat, ops, cur, i + 1);
                matched = None;
                state = None;
                if i >= ops.len() {
                    break;
                }
            }
            let mut next = state.take().unwrap_or_default();
            next.push(code(&ops[i]));
            match node(&next) {
                Node::None => {
                    state = None;
                    i += 1;
                    continue;
                }
                Node::Part => {
                    state = Some(next);
                    i += 1;
                    continue;
                }
                Node::Full(pat) => {
                    let cur = i;
                    i += 1;
                    if !check(pat, ops, cur) {
                        state = None;
                        continue;
                    }
                    matched = Some((pat, cur));
                    state = None;
                }
            }
        }
        // flush: a match still open is processed at the end of the list, and the walk goes on from where it says
        match matched.take() {
            Some((pat, cur)) => {
                let len = ops.len();
                i = process(pat, ops, cur, len);
                state = None;
            }
            None => break,
        }
    }
}

fn check(pat: Pat, ops: &[Op], cur: usize) -> bool {
    match pat {
        Pat::ImageRepeat => {
            let t = transform_of(&ops[cur - 2]);
            t[1] == 0.0 && t[2] == 0.0
        }
        Pat::PathFold => {
            let Op::ConstructPath { paint, .. } = &ops[cur - 1] else { return false };
            if !paint.strokes() {
                return true;
            }
            let t = transform_of(&ops[cur - 2]);
            t[0] == 1.0 && t[1] == 0.0 && t[2] == 0.0 && t[3] == 1.0
        }
        _ => true,
    }
}

fn is(ops: &[Op], i: usize, c: Code) -> bool {
    ops.get(i).is_some_and(|o| code(o) == c)
}

fn iterate(pat: Pat, ops: &[Op], cur: usize, i: usize) -> bool {
    match pat {
        Pat::InlineGroup | Pat::MaskGroup => {
            let first = cur - 3;
            let want = if pat == Pat::InlineGroup { Code::PaintInlineImage } else { Code::PaintImageMask };
            match (i - first) % 4 {
                0 => is(ops, i, Code::Save),
                1 => is(ops, i, Code::Transform),
                2 => is(ops, i, want),
                _ => is(ops, i, Code::Restore),
            }
        }
        Pat::ImageRepeat => {
            let first = cur - 3;
            match (i - first) % 4 {
                0 => is(ops, i, Code::Save),
                1 => {
                    let Op::Transform(t) = &ops[i] else { return false };
                    let f = transform_of(&ops[cur - 2]);
                    t[0] == f[0] && t[1] == 0.0 && t[2] == 0.0 && t[3] == f[3]
                }
                2 => match (&ops[i], &ops[cur - 1]) {
                    (Op::PaintImage { id, .. }, Op::PaintImage { id: first_id, .. }) => id == first_id,
                    _ => false,
                },
                _ => is(ops, i, Code::Restore),
            }
        }
        Pat::TextGroup => {
            let first = cur - 4;
            match (i - first) % 5 {
                0 => is(ops, i, Code::BeginText),
                1 => is(ops, i, Code::SetFont),
                2 => is(ops, i, Code::SetTextMatrix),
                // (pdf.js compares the shown text's arguments with the first setFont's: never the same, so the
                // grouping always stops here)
                3 => false,
                _ => is(ops, i, Code::EndText),
            }
        }
        Pat::PathFold => false,
    }
}

/// The optimizer's processFn: groups made (or not) -> the index the walk goes on from.
fn process(pat: Pat, ops: &mut Vec<Op>, cur: usize, i: usize) -> usize {
    match pat {
        Pat::InlineGroup => {
            let first = cur - 3;
            let count = ((i - first) / 4).min(200);
            if count < 10 {
                return i - (i - first) % 4;
            }
            ops.splice(first..first + count * 4, [Op::ImageGroup]);
            first + 1
        }
        Pat::MaskGroup => {
            let first = cur - 3;
            let mut count = (i - first) / 4;
            if count < 10 {
                return i - (i - first) % 4;
            }
            let t0 = transform_of(&ops[cur - 2]);
            let id0 = match &ops[cur - 1] {
                Op::PaintImageMask { ident, .. } => *ident,
                _ => usize::MAX,
            };
            let mut same = false;
            if t0[1] == t0[2] {
                same = true;
                for q in 1..count {
                    let t = transform_of(&ops[cur - 2 + 4 * q]);
                    let id = match &ops[cur - 1 + 4 * q] {
                        Op::PaintImageMask { ident, .. } => *ident,
                        _ => usize::MAX - 1,
                    };
                    if id != id0 || t[0] != t0[0] || t[1] != t0[1] || t[2] != t0[2] || t[3] != t0[3] {
                        if q < 10 {
                            same = false;
                        } else {
                            count = q;
                        }
                        break;
                    }
                }
            }
            count = if same { count.min(1000) } else { count.min(100) };
            ops.splice(first..first + count * 4, [Op::ImageGroup]);
            first + 1
        }
        Pat::ImageRepeat => {
            let first = cur - 3;
            let count = ((i - first) / 4).min(1000);
            if count < 3 {
                return i - (i - first) % 4;
            }
            ops.splice(first..first + count * 4, [Op::ImageGroup]);
            first + 1
        }
        Pat::TextGroup => {
            let first_bt = cur - 4;
            let mut count = ((i - first_bt) / 5).min(1000);
            if count < 3 {
                return i - (i - first_bt) % 5;
            }
            // (the merged groups lose their endText / beginText / setFont: the same text drawn)
            let mut i_first = first_bt;
            if first_bt >= 4 && code(&ops[first_bt - 4]) == Code::SetFont && code(&ops[first_bt - 3]) == Code::SetTextMatrix && code(&ops[first_bt - 2]) == Code::ShowText && code(&ops[first_bt - 1]) == Code::EndText && ops[first_bt - 4] == ops[cur - 3] {
                count += 1;
                i_first -= 5;
            }
            let mut i_end = i_first + 4;
            for _ in 1..count {
                ops.drain(i_end..i_end + 3);
                i_end += 2;
            }
            i_end + 1
        }
        Pat::PathFold => {
            let first = cur - 3;
            let t = transform_of(&ops[cur - 2]);
            let mut path = ops[cur - 1].clone();
            if let Op::ConstructPath { data: Some(d), .. } = &mut path {
                let ap = |x: f32, y: f32| -> (f32, f32) {
                    let (x, y) = (x as f64, y as f64);
                    ((x * t[0] + y * t[2] + t[4]) as f32, (x * t[1] + y * t[3] + t[5]) as f32)
                };
                for el in d.iter_mut() {
                    match el {
                        PathEl::MoveTo(x, y) | PathEl::LineTo(x, y) => {
                            let (a, b) = ap(*x, *y);
                            *x = a;
                            *y = b;
                        }
                        PathEl::CurveTo(x1, y1, x2, y2, x3, y3) => {
                            let (a, b) = ap(*x1, *y1);
                            let (c, d2) = ap(*x2, *y2);
                            let (e, f) = ap(*x3, *y3);
                            (*x1, *y1, *x2, *y2, *x3, *y3) = (a, b, c, d2, e, f);
                        }
                        PathEl::Close => {}
                    }
                }
            }
            ops.splice(first..first + 4, [path]);
            first + 1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(paint: Paint) -> Op {
        Op::ConstructPath { paint, data: Some(vec![PathEl::MoveTo(0.0, 0.0), PathEl::LineTo(10.0, 0.0)]) }
    }

    #[test]
    fn a_translated_stroke_is_folded_into_its_points() {
        let mut ops = vec![Op::Save, Op::Transform([1.0, 0.0, 0.0, 1.0, 5.0, 7.0]), path(Paint::Stroke), Op::Restore, Op::Other("J")];
        optimize(&mut ops);
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0], Op::ConstructPath { paint: Paint::Stroke, data: Some(vec![PathEl::MoveTo(5.0, 7.0), PathEl::LineTo(15.0, 7.0)]) });
    }

    #[test]
    fn a_scaled_stroke_keeps_its_transform_and_a_fill_does_not() {
        let mut ops = vec![Op::Save, Op::Transform([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]), path(Paint::Stroke), Op::Restore];
        optimize(&mut ops);
        assert_eq!(ops.len(), 4, "the pen would change: kept");
        let mut ops = vec![Op::Save, Op::Transform([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]), path(Paint::Fill), Op::Restore];
        optimize(&mut ops);
        assert_eq!(ops.len(), 1);
    }

    #[test]
    fn three_alike_pictures_are_one_group() {
        let mut ops = vec![];
        for k in 0..3 {
            ops.extend([Op::Save, Op::Transform([10.0, 0.0, 0.0, 10.0, k as f64, 0.0]), Op::PaintImage { id: "img1".into(), w: 1.0, h: 1.0, src: Arc::new(ImgRef::XObject((1, 0))) }, Op::Restore]);
        }
        ops.push(Op::Other("J"));
        optimize(&mut ops);
        assert_eq!(ops, vec![Op::ImageGroup, Op::Other("J")]);
        let mut two = vec![];
        for k in 0..2 {
            two.extend([Op::Save, Op::Transform([10.0, 0.0, 0.0, 10.0, k as f64, 0.0]), Op::PaintImage { id: "img1".into(), w: 1.0, h: 1.0, src: Arc::new(ImgRef::XObject((1, 0))) }, Op::Restore]);
        }
        let before = two.clone();
        optimize(&mut two);
        assert_eq!(two, before, "two are left alone");
    }
}
