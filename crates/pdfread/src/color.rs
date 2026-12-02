//! Colours as pdf.js hands them to its canvas: every colour space's colour as '#rrggbb' (gray, RGB, pdf.js's CMYK
//! polynomial, indexed through its table, ICC by its component count; a separation's tint through a type 2 function
//! when it has one, else read as its darkness - an approximation). A pattern has no '#rrggbb'.

use crate::doc::{num, Pdf};
use lopdf::{Dictionary, Object};

/// A colour space.
#[derive(Clone, Debug, PartialEq)]
pub enum Cs {
    Gray,
    Rgb,
    Cmyk,
    Indexed { base: Box<Cs>, hival: usize, lookup: Vec<u8> },
    /// Separation / DeviceN: n tints into an alternate space through a type 2 function (c0, c1, exponent).
    Tint { n: usize, alt: Box<Cs>, f2: Option<(Vec<f64>, Vec<f64>, f64)> },
    Pattern,
}

impl Cs {
    pub fn comps(&self) -> usize {
        match self {
            Cs::Gray | Cs::Indexed { .. } => 1,
            Cs::Rgb => 3,
            Cs::Cmyk => 4,
            Cs::Tint { n, .. } => *n,
            Cs::Pattern => 1,
        }
    }

    /// The colour as 0..255 floats (before the Uint8 clamp).
    pub fn rgb(&self, v: &[f64]) -> [f64; 3] {
        let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
        match self {
            Cs::Gray | Cs::Pattern => {
                let c = at(0) * 255.0;
                [c, c, c]
            }
            Cs::Rgb => [at(0) * 255.0, at(1) * 255.0, at(2) * 255.0],
            Cs::Cmyk => cmyk(at(0), at(1), at(2), at(3)),
            Cs::Indexed { base, hival, lookup } => {
                let idx = (at(0).max(0.0) as usize).min(*hival);
                let n = base.comps();
                let comps: Vec<f64> = (0..n).map(|k| lookup.get(idx * n + k).copied().unwrap_or(0) as f64 / 255.0).collect();
                base.rgb(&comps)
            }
            Cs::Tint { n, alt, f2 } => match f2 {
                Some((c0, c1, e)) if *n == 1 => {
                    let t = at(0).clamp(0.0, 1.0).powf(*e);
                    let out: Vec<f64> = c0.iter().zip(c1.iter()).map(|(a, b)| a + t * (b - a)).collect();
                    alt.rgb(&out)
                }
                _ => {
                    // (an approximation: the tints' darkness)
                    let t = (0..*n).map(at).fold(0.0f64, f64::max).clamp(0.0, 1.0);
                    let c = (1.0 - t) * 255.0;
                    [c, c, c]
                }
            },
        }
    }

    /// The colour as pdf.js writes it: '#rrggbb'.
    pub fn hex(&self, v: &[f64]) -> String {
        let [r, g, b] = self.rgb(v);
        format!("#{:02x}{:02x}{:02x}", clamp8(r), clamp8(g), clamp8(b))
    }
}

/// A Uint8ClampedArray store: rounded half to even, clamped.
fn clamp8(v: f64) -> u8 {
    if v.is_nan() {
        return 0;
    }
    let c = v.clamp(0.0, 255.0);
    let f = c.floor();
    let d = c - f;
    let r = if d > 0.5 || (d == 0.5 && (f as i64) % 2 == 1) { f + 1.0 } else { f };
    r as u8
}

/// pdf.js DeviceCmykCS: its polynomial fit.
fn cmyk(c: f64, m: f64, y: f64, k: f64) -> [f64; 3] {
    [
        255.0 + c * (-4.387332384609988 * c + 54.48615194189176 * m + 18.82290502165302 * y + 212.25662451639585 * k + -285.2331026137004)
            + m * (1.7149763477362134 * m - 5.6096736904047315 * y + -17.873870861415444 * k - 5.497006427196366)
            + y * (-2.5217340131683033 * y - 21.248923337353073 * k + 17.5119270841813)
            + k * (-21.86122147463605 * k - 189.48180835922747),
        255.0 + c * (8.841041422036149 * c + 60.118027045597366 * m + 6.871425592049007 * y + 31.159100130055922 * k + -79.2970844816548)
            + m * (-15.310361306967817 * m + 17.575251261109482 * y + 131.35250912493976 * k - 190.9453302588951)
            + y * (4.444339102852739 * y + 9.8632861493405 * k - 24.86741582555878)
            + k * (-20.737325471181034 * k - 187.80453709719578),
        255.0 + c * (0.8842522430003296 * c + 8.078677503112928 * m + 30.89978309703729 * y - 0.23883238689178934 * k + -14.183576799673286)
            + m * (10.49593273432072 * m + 63.02378494754052 * y + 50.606957656360734 * k - 112.23884253719248)
            + y * (0.03296041114873217 * y + 115.60384449646641 * k + -193.58209356861505)
            + k * (-22.33816807309886 * k - 180.12613974708367),
    ]
}

/// A colour space from its name or object (resources: the ColorSpace dictionary to look names up in).
pub fn parse_cs(pdf: &Pdf, o: &Object, resources: Option<&Dictionary>, depth: u32) -> Option<Cs> {
    if depth > 8 {
        return None;
    }
    let o = pdf.resolve(o);
    match o {
        Object::Name(n) => {
            let n = String::from_utf8_lossy(n);
            match n.as_ref() {
                "DeviceGray" | "G" | "CalGray" => Some(Cs::Gray),
                "DeviceRGB" | "RGB" | "CalRGB" => Some(Cs::Rgb),
                "DeviceCMYK" | "CMYK" => Some(Cs::Cmyk),
                "Pattern" => Some(Cs::Pattern),
                other => {
                    let res = resources?;
                    let d = pdf.get_dict(res, "ColorSpace")?;
                    let v = d.get(other.as_bytes()).ok()?;
                    parse_cs(pdf, v, None, depth + 1)
                }
            }
        }
        Object::Array(a) if !a.is_empty() => {
            let family = crate::doc::name(pdf.resolve(&a[0])).unwrap_or_default();
            match family.as_str() {
                "DeviceGray" | "CalGray" => Some(Cs::Gray),
                "DeviceRGB" | "CalRGB" | "Lab" => Some(if family == "Lab" { Cs::Rgb } else { Cs::Rgb }),
                "DeviceCMYK" => Some(Cs::Cmyk),
                "Pattern" => Some(Cs::Pattern),
                "ICCBased" => {
                    let n = match a.get(1).map(|x| pdf.resolve(x)) {
                        Some(Object::Stream(s)) => s.dict.get(b"N").ok().and_then(num).unwrap_or(3.0) as usize,
                        _ => 3,
                    };
                    Some(match n {
                        1 => Cs::Gray,
                        4 => Cs::Cmyk,
                        _ => Cs::Rgb,
                    })
                }
                "Indexed" | "I" => {
                    let base = parse_cs(pdf, a.get(1)?, resources, depth + 1)?;
                    let hival = a.get(2).map(|x| pdf.resolve(x)).and_then(num).unwrap_or(0.0) as usize;
                    let lookup = match a.get(3).map(|x| pdf.resolve(x)) {
                        Some(Object::String(s, _)) => s.clone(),
                        Some(s @ Object::Stream(_)) => pdf.stream_bytes(s).unwrap_or_default(),
                        _ => vec![],
                    };
                    Some(Cs::Indexed { base: Box::new(base), hival, lookup })
                }
                "Separation" | "DeviceN" => {
                    let n = if family == "Separation" {
                        1
                    } else {
                        match a.get(1).map(|x| pdf.resolve(x)) {
                            Some(Object::Array(names)) => names.len().max(1),
                            _ => 1,
                        }
                    };
                    let alt = a.get(2).and_then(|x| parse_cs(pdf, x, resources, depth + 1)).unwrap_or(Cs::Gray);
                    let f2 = a.get(3).and_then(|f| {
                        let d = match pdf.resolve(f) {
                            Object::Dictionary(d) => d,
                            Object::Stream(s) => &s.dict,
                            _ => return None,
                        };
                        if pdf.get_num(d, "FunctionType")? != 2.0 {
                            return None;
                        }
                        let c0 = pdf.get_nums(d, "C0").unwrap_or_else(|| vec![0.0]);
                        let c1 = pdf.get_nums(d, "C1").unwrap_or_else(|| vec![1.0]);
                        Some((c0, c1, pdf.get_num(d, "N").unwrap_or(1.0)))
                    });
                    Some(Cs::Tint { n, alt: Box::new(alt), f2 })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_colours_read_as_pdfjs_writes_them() {
        assert_eq!(Cs::Gray.hex(&[0.0]), "#000000");
        assert_eq!(Cs::Gray.hex(&[0.592]), "#979797");
        assert_eq!(Cs::Rgb.hex(&[1.0, 0.0, 0.5]), "#ff0080");
        // pure black ink is not quite black on screen
        let k = Cs::Cmyk.hex(&[0.0, 0.0, 0.0, 1.0]);
        assert_ne!(k, "#000000");
        assert_eq!(Cs::Cmyk.hex(&[0.0, 0.0, 0.0, 0.0]), "#ffffff");
    }

    #[test]
    fn halves_round_to_even_as_a_clamped_array_does() {
        assert_eq!(clamp8(0.5), 0);
        assert_eq!(clamp8(1.5), 2);
        assert_eq!(clamp8(127.5), 128);
        assert_eq!(clamp8(300.0), 255);
        assert_eq!(clamp8(-3.0), 0);
    }
}
