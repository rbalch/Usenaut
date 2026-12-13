//! `prefs/video.toml` and `prefs/music.toml` loading.
//!
//! The defaults for video prefs are not written in code: they are the shipped example
//! file `docs/examples/prefs/video.toml`, embedded at compile time. A user's file is
//! deep-merged over it (tables merge key by key, so a partial `[size_bands]` keeps the
//! other tiers), then deserialised. Unknown keys are an error that names the key.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::config::{describe_toml_error, load_toml_or_default};
use crate::error::{Error, Result};

/// The shipped example prefs, which are also the defaults.
const EXAMPLE_VIDEO_PREFS: &str = include_str!("../../../docs/examples/prefs/video.toml");

/// One codec preference tier: a single codec, or a group the user is indifferent between.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum CodecTier {
    One(String),
    Group(Vec<String>),
}

/// The whole of `prefs/video.toml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VideoPrefs {
    pub quality: Quality,
    pub language: Language,
    pub limits: Limits,
    pub sources: Sources,
    /// Size sweet spot per source tier, keyed by tier name (`remux`, `bluray`, ...).
    pub size_bands: BTreeMap<String, SizeBand>,
    pub hdr: HdrPolicy,
    pub weights: Weights,
    pub releases: ReleaseBonuses,
    pub movies: MediaOverrides,
    pub tv: TvPrefs,
    /// The quality bar a shortlist is reported against, per kind.
    pub bar: BarPrefs,
}

impl VideoPrefs {
    /// Parse the embedded example file.
    pub fn defaults() -> Result<Self> {
        let path = Path::new("docs/examples/prefs/video.toml");
        let table = parse_table(path, EXAMPLE_VIDEO_PREFS)?;
        finish(path, table)
    }

    /// Load `<config_dir>/prefs/video.toml`; a missing file gives the defaults.
    pub fn load(config_dir: &Path) -> Result<Self> {
        let path = config_dir.join("prefs").join("video.toml");
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::from_text(&path, &text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::defaults(),
            Err(source) => Err(Error::Io { path, source }),
        }
    }

    /// Parse prefs from TOML text, merged over the defaults.
    pub fn from_toml_str(text: &str) -> Result<Self> {
        Self::from_text(Path::new("prefs/video.toml"), text)
    }

    fn from_text(path: &Path, text: &str) -> Result<Self> {
        let mut table = parse_table(
            Path::new("docs/examples/prefs/video.toml"),
            EXAMPLE_VIDEO_PREFS,
        )?;
        merge(&mut table, parse_table(path, text)?);
        finish(path, table)
    }
}

fn parse_table(path: &Path, text: &str) -> Result<toml::Table> {
    toml::from_str(text).map_err(|e| Error::Parse {
        path: path.to_path_buf(),
        message: describe_toml_error(text, &e),
    })
}

/// Deep merge: tables merge key by key, anything else in `over` replaces `base`.
fn merge(base: &mut toml::Table, over: toml::Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(b)), toml::Value::Table(o)) => merge(b, o),
            (_, v) => {
                base.insert(key, v);
            }
        }
    }
}

fn finish(path: &Path, table: toml::Table) -> Result<VideoPrefs> {
    let prefs: VideoPrefs = table.try_into().map_err(|e| Error::Parse {
        path: path.to_path_buf(),
        message: describe_toml_error("", &e),
    })?;
    if !(0.0..=1.0).contains(&prefs.tv.min_primary_coverage) {
        return Err(Error::Invalid {
            path: path.to_path_buf(),
            key: "tv.min_primary_coverage".to_owned(),
            reason: "needs 0.0 <= min_primary_coverage <= 1.0".to_owned(),
        });
    }
    if !(0.0..=1.0).contains(&prefs.tv.coverage_tolerance) {
        return Err(Error::Invalid {
            path: path.to_path_buf(),
            key: "tv.coverage_tolerance".to_owned(),
            reason: "needs 0.0 <= coverage_tolerance <= 1.0".to_owned(),
        });
    }
    for (tier, band) in &prefs.size_bands {
        let ok = band.min_gb_per_hour >= 0.0 && band.min_gb_per_hour <= band.max_gb_per_hour;
        if !ok {
            return Err(Error::Invalid {
                path: path.to_path_buf(),
                key: format!("size_bands.{tier}"),
                reason: "needs 0 <= min_gb_per_hour <= max_gb_per_hour".to_owned(),
            });
        }
    }
    Ok(prefs)
}

/// `[quality]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    pub strategy: String,
    /// Most preferred first.
    pub resolutions: Vec<String>,
    /// Most preferred first; an inner list means indifferent between its members.
    pub codecs: Vec<CodecTier>,
    pub codec_fallback: String,
}

/// `[language]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Language {
    pub audio: Vec<String>,
    /// Drop releases known to lack the wanted audio.
    pub require: bool,
    /// Points subtracted when the wanted language is only a secondary track.
    pub dual_audio_penalty: u32,
    /// Countries whose alternative film titles are searched for when a movie is hard to find.
    #[serde(default = "default_title_countries")]
    pub title_countries: Vec<String>,
}

/// The countries whose alternative titles are searched: where English-language releases are named.
fn default_title_countries() -> Vec<String> {
    ["US", "GB", "CA", "AU", "NZ", "IE"]
        .map(str::to_owned)
        .to_vec()
}

/// `[limits]`: hard caps that run before scoring and the LLM. Sizes in GB.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub min_size_gb: Option<f64>,
    pub max_size_gb: Option<f64>,
    /// Anything shorter than this many minutes is a sample, whatever its name says.
    pub min_runtime_mins: u32,
}

/// `[sources]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sources {
    /// Source tags that are never acceptable.
    pub block: Vec<String>,
    /// Best first.
    pub ladder: Vec<String>,
}

/// A size sweet spot in GB per hour of runtime.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeBand {
    pub min_gb_per_hour: f64,
    pub max_gb_per_hour: f64,
}

/// `[hdr]`: score adjustments (positive is a bonus, negative a penalty).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HdrPolicy {
    pub hdr10: i32,
    pub hdr10_plus: i32,
    /// Dolby Vision with an HDR10 fallback layer.
    pub dolby_vision_with_fallback: i32,
    /// DV-only releases (profile 5) that fall back to garbled colour on non-DV clients.
    pub dolby_vision_only: i32,
    pub atmos: i32,
}

/// `[weights]`: the additive scoring weights, one per scoring dimension.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weights {
    pub resolution: i32,
    pub source: i32,
    pub codec: i32,
    pub size: i32,
    pub hdr: i32,
    pub audio: i32,
    /// Points taken off a release the LLM flags as fake or spam.
    pub suspicious: i32,
}

/// `[releases]`: points for a corrected release (a PROPER or REPACK fixes a bad original).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseBonuses {
    pub proper_bonus: i32,
    pub repack_bonus: i32,
}

/// `[movies]`: overrides that apply to movies only.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaOverrides {
    pub min_size_gb: Option<f64>,
    pub max_size_gb: Option<f64>,
}

/// A quality bar: the lowest resolution a release must reach to count as good enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub enum Bar {
    P720,
    P1080,
    P2160,
}

impl Bar {
    /// The height in pixels a release must reach to meet this bar.
    pub fn height(self) -> u16 {
        match self {
            Bar::P720 => 720,
            Bar::P1080 => 1080,
            Bar::P2160 => 2160,
        }
    }

    /// The bars, lowest first, with their labels.
    const ALL: [(Bar, &'static str); 3] = [
        (Bar::P720, "720p"),
        (Bar::P1080, "1080p"),
        (Bar::P2160, "2160p"),
    ];
}

impl std::fmt::Display for Bar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Bar::P720 => "720p",
            Bar::P1080 => "1080p",
            Bar::P2160 => "2160p",
        })
    }
}

impl std::str::FromStr for Bar {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        Bar::ALL
            .iter()
            .find(|(_, label)| *label == text)
            .map(|(bar, _)| *bar)
            .ok_or_else(|| format!("{text:?} is not a bar: use 2160p, 1080p or 720p"))
    }
}

impl TryFrom<String> for Bar {
    type Error = String;

    fn try_from(text: String) -> std::result::Result<Self, String> {
        text.parse()
    }
}

/// `[bar]`: the quality bar a request is held to unless its words or `--bar` say otherwise.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarPrefs {
    pub movies: Bar,
    pub tv: Bar,
}

impl Default for BarPrefs {
    fn default() -> Self {
        Self {
            movies: Bar::P1080,
            tv: Bar::P1080,
        }
    }
}

/// `[tv]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TvPrefs {
    pub match_sister_episodes: bool,
    pub min_size_gb: Option<f64>,
    pub max_size_gb: Option<f64>,
    /// The share of a season's aired episodes a release must cover to count as covering all
    /// of it, 0.0 to 1.0.
    pub min_primary_coverage: f64,
    /// How close, as a share, a release short of full coverage must come to the best such
    /// release's episode count to be ranked by quality instead of by count, 0.0 to 1.0.
    #[serde(default = "default_coverage_tolerance")]
    pub coverage_tolerance: f64,
}

fn default_coverage_tolerance() -> f64 {
    0.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tv_table_without_coverage_tolerance_gets_a_tenth() {
        let tv =
            toml::from_str::<TvPrefs>("match_sister_episodes = true\nmin_primary_coverage = 1.0\n");
        assert_eq!(
            tv.as_ref().map(|t| t.coverage_tolerance).ok(),
            Some(0.1),
            "{tv:?}"
        );
    }
}

/// `prefs/music.toml`. Parsed but unused in this plan.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MusicPrefs {
    pub quality: MusicQuality,
}

impl MusicPrefs {
    /// Load `<config_dir>/prefs/music.toml`; a missing file gives the defaults.
    pub fn load(config_dir: &Path) -> Result<Self> {
        load_toml_or_default(&config_dir.join("prefs").join("music.toml"))
    }
}

/// `[quality]` in the music prefs.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MusicQuality {
    pub formats: Vec<String>,
    pub bitrate: Vec<String>,
}

impl Default for MusicQuality {
    fn default() -> Self {
        Self {
            formats: vec!["mp3".to_owned()],
            bitrate: Vec::new(),
        }
    }
}
