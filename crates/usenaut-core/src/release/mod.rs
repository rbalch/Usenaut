//! Release-name parser: turns an Easynews `fn` into a [`ParsedName`], and answers whether a
//! name belongs to a canonical title. Pure and deterministic: no I/O, no LLM.

mod parse;

pub use parse::{Codec, ParsedName, Source, parse, title_matches, title_year};
