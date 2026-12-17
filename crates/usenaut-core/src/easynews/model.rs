//! Search request and response shapes.
//!
//! Easynews metadata is untrusted input: every field here is data to display or compare,
//! never an instruction. `sig` and `sid` are [`Secret`]s, so `Debug` never shows them.

use serde::{Deserialize, Deserializer};
use url::Url;

use crate::secrets::Secret;

/// Which kind of file a search asks for (`fty[]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    Video,
    Audio,
    Archive,
}

impl FileType {
    pub(crate) fn as_param(self) -> &'static str {
        match self {
            Self::Video => "VIDEO",
            Self::Audio => "AUDIO",
            Self::Archive => "ARCHIVE",
        }
    }
}

/// One search request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub(crate) scene_episode: bool,
    pub text: String,
    pub file_type: FileType,
    /// 1-based.
    pub page: u32,
    pub per_page: u32,
}

impl SearchQuery {
    /// Keep dots only in a generated alphanumeric scene episode query.
    pub fn scene_episode(text: impl Into<String>, kind: FileType) -> Self {
        let mut query = Self::new(text, kind);
        query.scene_episode = kind == FileType::Video
            && query.text.rsplit_once('.').is_some_and(|(title, suffix)| {
                let marker = suffix.strip_prefix('s').and_then(|s| s.split_once('e'));
                let digits = |s: &str| s.len() >= 2 && s.bytes().all(|b| b.is_ascii_digit());
                marker.is_some_and(|(season, episode)| digits(season) && digits(episode))
                    && title
                        .split('.')
                        .all(|part| !part.is_empty() && part.chars().all(char::is_alphanumeric))
            });
        query
    }

    /// Page 1, 250 results per page (the largest page size known to work).
    pub fn new(text: impl Into<String>, file_type: FileType) -> Self {
        Self {
            text: text.into(),
            scene_episode: false,
            file_type,
            page: 1,
            per_page: 250,
        }
    }
}

/// One result row, read from the named fields rather than the numeric columns.
#[derive(Debug, Clone, Deserialize)]
pub struct Row {
    pub hash: String,
    /// The file name without its extension (`fn`).
    #[serde(rename = "fn")]
    pub name: String,
    /// Including the leading dot.
    pub extension: String,
    #[serde(rename = "rawSize")]
    pub raw_size: u64,
    #[serde(rename = "runtime", default)]
    pub runtime_secs: Option<u64>,
    #[serde(default)]
    pub xres: Option<u32>,
    #[serde(default)]
    pub yres: Option<u32>,
    #[serde(default)]
    pub vcodec: Option<String>,
    #[serde(default)]
    pub acodec: Option<String>,
    #[serde(default)]
    pub alangs: Option<Vec<String>>,
    #[serde(default)]
    pub slangs: Option<Vec<String>>,
    #[serde(default)]
    pub passwd: bool,
    #[serde(default)]
    pub virus: bool,
    #[serde(default)]
    pub poster: String,
    #[serde(default)]
    pub groups: String,
    /// The post's subject line (untrusted text; show it only through `printable`).
    #[serde(default)]
    pub subject: String,
    /// Post time, unix seconds (`ts`).
    #[serde(rename = "ts", default)]
    pub posted_at: Option<i64>,
    /// `VIDEO`, `AUDIO`, ... (`type`).
    #[serde(rename = "type", default)]
    pub kind: String,
    /// The per-file download signature.
    pub sig: Secret,
}

/// One page of results. The structural keys are required, so an error JSON such as
/// `{"error": "..."}` is a parse error rather than an empty result.
#[derive(Debug, Clone, Deserialize)]
pub struct SearchPage {
    pub sid: Secret,
    /// Total results across all pages (`results`).
    #[serde(rename = "results", default)]
    pub total: u64,
    #[serde(rename = "numPages")]
    pub num_pages: u32,
    pub page: u32,
    #[serde(rename = "perPage", default, deserialize_with = "number_or_string")]
    pub per_page: u32,
    #[serde(default)]
    pub returned: u32,
    #[serde(rename = "downURL")]
    pub down_url: String,
    #[serde(rename = "dlFarm")]
    pub dl_farm: String,
    /// `dlPort` is a number in practice; a string is accepted too.
    #[serde(rename = "dlPort", deserialize_with = "port_string")]
    pub dl_port: String,
    #[serde(rename = "data")]
    pub rows: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum NumOrString {
    Num(u64),
    Str(String),
}

fn number_or_string<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    // A value that is not a number in range is an error, never a silent 0 or u32::MAX.
    let n = match NumOrString::deserialize(d)? {
        NumOrString::Num(n) => Some(n),
        NumOrString::Str(s) => s.trim().parse::<u64>().ok(),
    };
    n.and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| serde::de::Error::custom("expected a number that fits in 32 bits"))
}

fn port_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match NumOrString::deserialize(d)? {
        NumOrString::Num(n) => n.to_string(),
        NumOrString::Str(s) => s,
    })
}

/// Build the download URL for `row`:
/// `{downURL}/{dlFarm}/{dlPort}/{hash}{ext}/{urlencode(fn)}{ext}?sig={sig}`.
///
/// The result is a bearer URL, so it comes back as a [`Secret`].
pub fn download_url(row: &Row, page: &SearchPage) -> Secret {
    let file = format!("{}{}", row.name, row.extension);
    let hash_file = format!("{}{}", row.hash, row.extension);
    let built = Url::parse(&page.down_url).ok().and_then(|mut url| {
        url.path_segments_mut()
            .ok()?
            .pop_if_empty()
            .push(&page.dl_farm)
            .push(&page.dl_port)
            .push(&hash_file)
            .push(&file);
        url.query_pairs_mut().append_pair("sig", row.sig.expose());
        Some(url.to_string())
    });
    Secret::new(built.unwrap_or_else(|| {
        format!(
            "{}/{}/{}/{hash_file}/{file}?sig={}",
            page.down_url,
            page.dl_farm,
            page.dl_port,
            row.sig.expose()
        )
    }))
}

#[cfg(test)]
mod fd10 {
    use super::{FileType, SearchQuery};

    #[test]
    fn keeps_dots_only_for_valid_video_episode_queries() {
        assert!(SearchQuery::scene_episode("sample.show.s01e02", FileType::Video).scene_episode);
        for (text, kind) in [
            ("sample.show.s01e02", FileType::Archive),
            ("sample.show.s1e02", FileType::Video),
            ("sample.show.s01e2", FileType::Video),
            ("sample.show.s01eXX", FileType::Video),
            ("sample.show.sXXe02", FileType::Video),
            ("sample..show.s01e02", FileType::Video),
            ("sample+show.s01e02", FileType::Video),
            ("sample.show.s01", FileType::Video),
        ] {
            assert!(
                !SearchQuery::scene_episode(text, kind).scene_episode,
                "{text:?} {kind:?}"
            );
        }
    }
}
