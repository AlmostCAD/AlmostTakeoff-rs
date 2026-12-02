//! Decoding a drawing set's glyph codes: the port of the JS engine's fontdecode.js, truetype.js, pdffonts.js (the
//! font's facts as the file holds them: [`decode::RawFont`]), stdglyphs.js, fontorder.js, vocab.js and the character
//! checks of textlayer.js.
//!
//! - ToUnicode when present and trustworthy (a map that does not match the letters drawn while the font's own glyphs
//!   read is set aside: `wrong_map`);
//! - otherwise code -> glyph id (the program's own cmap) -> its 'post' name, or the standard Macintosh order;
//! - fonts whose order is shifted (the TrueType Roman fonts, a printer driver's) read by the shift their own text
//!   PROVES (English letter pairs by a clear margin, else the one shift the digits' shapes fit), never guessed;
//! - a glyph the library cannot name is reported (U+FFFD with its outline fingerprint), not invented.

pub mod cmap;
pub mod decode;
pub mod encoding;
pub mod fontorder;
pub mod library;
pub mod quality;
pub mod tables;
pub mod truetype;
pub mod vocab;

pub use decode::{char_of_name, decode_glyphs, make_decoders, printable, CidToGid, DecodeCache, Decoder, GlyphLib, RawFont, UNKNOWN};

pub use library::{font_name_key, learn_glyphs, match_fonts, sfnt_names, GlyphStore, InstalledFont};
