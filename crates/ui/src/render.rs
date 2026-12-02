//! Pages drawn to pixels (hayro) on a thread of their own, so the window keeps answering while a big sheet draws.
//! The window asks for a page at a scale; the newest ask wins, older ones still waiting are dropped.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings, render};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{Receiver, Sender, channel};

/// The longest side a drawn page may have, in pixels (what a GPU texture takes everywhere; in a browser, what WebGL2
/// takes on every device).
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_SIDE: f32 = 8192.0;
#[cfg(target_arch = "wasm32")]
pub const MAX_SIDE: f32 = 4096.0;
/// The most pixels a drawn page may have (in a browser fewer: a page is drawn inside one frame there).
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_PIXELS: f32 = 48.0e6;
#[cfg(target_arch = "wasm32")]
pub const MAX_PIXELS: f32 = 12.0e6;

/// A page drawn: which, at what scale (pixels per PDF point), its pixels (RGBA, premultiplied).
pub struct Drawn {
    pub page: usize,
    pub scale: f32,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

/// The scale a page is drawn at for `want` pixels per point: the nearest step of √2 under it, no bigger than the
/// texture limits allow for a page of `w` × `h` points.
pub fn scale_for(want: f32, w: f32, h: f32) -> f32 {
    let cap = (MAX_SIDE / w.max(h).max(1.0)).min((MAX_PIXELS / (w * h).max(1.0)).sqrt());
    let step = std::f32::consts::SQRT_2;
    let k = (want.max(0.05).ln() / step.ln()).ceil();
    step.powf(k).min(cap)
}

/// Draws one page at a scale.
pub fn draw_page(pdf: &Pdf, page: usize, scale: f32) -> Option<Drawn> {
    let p = pdf.pages().get(page.checked_sub(1)?)?;
    let settings = RenderSettings { x_scale: scale, y_scale: scale, bg_color: WHITE, ..Default::default() };
    let pix = render(p, &RenderCache::new(), &InterpreterSettings::default(), &settings);
    Some(Drawn { page, scale, size: [pix.width() as usize, pix.height() as usize], rgba: pix.data_as_u8_slice().to_vec() })
}

/// The drawing thread of one set (on the web, where there are no threads, the page asked for is drawn when the
/// window next takes the drawn pages).
#[cfg(not(target_arch = "wasm32"))]
pub struct Renderer {
    ask: Sender<(usize, f32)>,
    done: Receiver<Drawn>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Renderer {
    /// A thread over `pdf`; `wake` is called when a page is drawn.
    pub fn new(pdf: Arc<Vec<u8>>, wake: impl Fn() + Send + 'static) -> Renderer {
        let (ask, asks) = channel::<(usize, f32)>();
        let (tell, done) = channel();
        std::thread::Builder::new()
            .name("page drawing".into())
            .spawn(move || {
                let Ok(doc) = Pdf::new(pdf.as_ref().clone()) else { return };
                while let Ok(mut job) = asks.recv() {
                    while let Ok(newer) = asks.try_recv() {
                        job = newer;
                    }
                    if let Some(d) = draw_page(&doc, job.0, job.1) {
                        if tell.send(d).is_err() {
                            return;
                        }
                        wake();
                    }
                }
            })
            .expect("a thread to draw pages on");
        Renderer { ask, done }
    }

    /// Asks for page n at a scale.
    pub fn ask(&self, page: usize, scale: f32) {
        let _ = self.ask.send((page, scale));
    }

    /// The pages drawn since the last call.
    pub fn take(&self) -> Vec<Drawn> {
        self.done.try_iter().collect()
    }
}

/// The pages of one set, drawn in the window's own frame (the web).
#[cfg(target_arch = "wasm32")]
pub struct Renderer {
    doc: Option<Pdf>,
    asked: std::cell::Cell<Option<(usize, f32)>>,
    wake: Box<dyn Fn()>,
}

#[cfg(target_arch = "wasm32")]
impl Renderer {
    pub fn new(pdf: Arc<Vec<u8>>, wake: impl Fn() + Send + 'static) -> Renderer {
        Renderer { doc: Pdf::new(pdf.as_ref().clone()).ok(), asked: std::cell::Cell::new(None), wake: Box::new(wake) }
    }

    /// Asks for page n at a scale: drawn at the next `take`.
    pub fn ask(&self, page: usize, scale: f32) {
        self.asked.set(Some((page, scale)));
        (self.wake)();
    }

    /// The page asked for, drawn now.
    pub fn take(&self) -> Vec<Drawn> {
        let Some((page, scale)) = self.asked.take() else { return vec![] };
        self.doc.as_ref().and_then(|d| draw_page(d, page, scale)).into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_step_and_stay_inside_the_texture_limits() {
        let a = scale_for(1.0, 2448.0, 1584.0);
        let b = scale_for(1.1, 2448.0, 1584.0);
        assert!(b > a, "a bigger ask draws finer");
        assert!(scale_for(1.05, 2448.0, 1584.0) == b, "asks close together share a step");
        assert!(scale_for(100.0, 2448.0, 1584.0) * 2448.0 <= MAX_SIDE + 0.5, "never wider than a texture");
    }

    #[test]
    fn the_thread_draws_the_newest_page_asked_for() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/pdf/sample-set.pdf")).unwrap();
        let r = Renderer::new(Arc::new(bytes), || {});
        r.ask(2, 0.125);
        let mut got = vec![];
        for _ in 0..500 {
            got.extend(r.take());
            if !got.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(got.first().map(|d| (d.page, d.size)), Some((2, [306, 198])));
    }

    #[test]
    fn a_page_draws_white_with_ink_on_it() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/pdf/sample-set.pdf")).unwrap();
        let pdf = Pdf::new(bytes).unwrap();
        let d = draw_page(&pdf, 2, 0.25).unwrap();
        assert_eq!(d.size, [612, 396], "a 34 x 22 inch sheet at a quarter of its points");
        let px = |i: usize| &d.rgba[i * 4..i * 4 + 4];
        let white = (0..d.size[0] * d.size[1]).filter(|&i| px(i) == [255, 255, 255, 255]).count();
        let dark = (0..d.size[0] * d.size[1]).filter(|&i| px(i)[0] < 128).count();
        assert!(white > d.size[0] * d.size[1] / 2, "mostly paper");
        assert!(dark > 100, "with the drawing's lines on it");
        assert!(draw_page(&pdf, 9, 1.0).is_none(), "no such page");
    }
}
