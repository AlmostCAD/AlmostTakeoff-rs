//! Words and lines from decoded glyphs (the JS engine's words.js), the page's text layer judged (textlayer.js's
//! page-level parts) and V8's sort, so every list comes out in the JS engine's order.

pub mod jsort;
pub mod textlayer;
pub mod words;

pub use jsort::{js_order, js_sort};
pub use words::{build_words, within, WordOpts};
