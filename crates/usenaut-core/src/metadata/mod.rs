//! Show and film metadata: the names, episode lists and runtimes a request is checked against.
//!
//! [`MetadataProvider`] is the one seam to TVmaze and TMDB; tests substitute a fake. What a provider
//! says is untrusted text: it is shown through the adapter's `printable`, and never reaches
//! an LLM prompt outside the untrusted block.

pub mod tmdb;
pub mod tvmaze;

use self::tmdb::Tmdb;
use self::tvmaze::Tvmaze;

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{Error, Result};

/// A calendar date, as TVmaze writes air dates (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// What "today" is; tests fix it.
pub trait Calendar: Send + Sync {
    fn today(&self) -> Date;
}

/// The system clock's date, in UTC.
pub struct SystemCalendar;

impl Calendar for SystemCalendar {
    fn today(&self) -> Date {
        // A clock before 1970 is a broken clock; the epoch is as good a day as any.
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Date::parse(&crate::history::format_utc(secs)).unwrap_or(Date {
            year: 1970,
            month: 1,
            day: 1,
        })
    }
}

impl Date {
    /// The leading `YYYY-MM-DD` of `text` (so a stamp with a time after it reads as its day),
    /// or `None` for anything else, including a month or day out of range.
    pub fn parse(text: &str) -> Option<Date> {
        let bytes = text.as_bytes();
        if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
            return None;
        }
        // Four, two and two digits: a sign or a space is not a digit.
        let field = |from: usize, to: usize| -> Option<u16> {
            let digits = text.get(from..to)?;
            if !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            digits.parse().ok()
        };
        let (month, day) = (field(5, 7)?, field(8, 10)?);
        ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(Date {
            year: field(0, 4)?,
            month: u8::try_from(month).ok()?,
            day: u8::try_from(day).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_normalised_to_lower_case_words() {
        assert_eq!(normalise_title("Dune: Part Two", true), "dune part two");
        assert_eq!(
            normalise_title("  Dune -- Part   Two! ", false),
            "dune part two"
        );
        assert_eq!(normalise_title("The Matrix", true), "matrix");
        assert_eq!(normalise_title("The Matrix", false), "the matrix");
        assert_eq!(normalise_title("the", true), "the");
        assert_eq!(
            normalise_title("Theory of Everything", true),
            "theory of everything"
        );
        assert_eq!(normalise_title("Amélie", false), "amélie");
        assert_eq!(normalise_title("", true), "");
    }

    #[test]
    fn a_date_reads_its_leading_day_and_nothing_malformed() {
        let day = Date {
            year: 1994,
            month: 1,
            day: 26,
        };
        assert_eq!(Date::parse("1994-01-26"), Some(day));
        assert_eq!(Date::parse("1994-01-26 14:30"), Some(day));
        assert_eq!(Date::parse("1994-01-26T00:00:00+00:00"), Some(day));
        for bad in [
            "",
            "1994",
            "1994-1-26",
            "94-01-26",
            "1994-13-01",
            "1994-00-10",
            "1994-01-00",
            "1994-01-32",
            "1994/01/26",
            "1994-01x26",
            "1994x01-26",
            "abcd-ef-gh",
            "1994-01-+6",
            "19944-01-2",
            "1994-01-2é",
        ] {
            assert_eq!(Date::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_date_displays_as_zero_padded_iso() {
        let d = Date {
            year: 995,
            month: 2,
            day: 3,
        };
        assert_eq!(d.to_string(), "0995-02-03");
    }

    #[test]
    fn dates_order_by_year_then_month_then_day() {
        let d = |year, month, day| Date { year, month, day };
        assert!(d(2026, 12, 9) < d(2026, 12, 10));
        assert!(d(2026, 12, 31) < d(2027, 1, 1));
        assert!(d(2026, 2, 28) < d(2026, 3, 1));
    }

    #[test]
    fn the_system_calendar_is_a_plausible_day() {
        let today = SystemCalendar.today();
        assert!(today.year >= 2026, "{today}");
        assert!((1..=12).contains(&today.month) && (1..=31).contains(&today.day));
    }
}

/// A show a title search found.
#[derive(Debug, Clone, PartialEq)]
pub struct ShowMatch {
    pub tvmaze_id: u32,
    pub name: String,
    pub premiered_year: Option<u16>,
    pub status: String,
}

/// A film a title search found.
#[derive(Debug, Clone, PartialEq)]
pub struct MovieMatch {
    pub tmdb_id: u32,
    pub title: String,
    pub year: Option<u16>,
    pub released: bool,
    pub popularity: f64,
    pub runtime_mins: Option<u32>,
}

impl MovieMatch {
    /// The first released exact title in provider rank order.
    pub(crate) fn released_title_index(hits: &[Self], normalised_title: &str) -> Option<usize> {
        hits.iter()
            .position(|hit| hit.released && normalise_title(&hit.title, true) == normalised_title)
    }
}

/// A title a film is known by in one country.
#[derive(Debug, Clone, PartialEq)]
pub struct AltTitle {
    /// ISO 3166-1 country code, as TMDB writes it.
    pub country: String,
    pub title: String,
}

/// What TMDB knows about one film beyond its name: the facts the title ladder builds queries
/// from. Untrusted text, like everything a provider says.
#[derive(Debug, Clone, PartialEq)]
pub struct FilmFacts {
    pub tmdb_id: u32,
    pub title: String,
    pub year: Option<u16>,
    pub runtime_mins: Option<u32>,
    /// `tt1055369`, when TMDB says.
    pub imdb_id: Option<String>,
    pub original_title: String,
    pub original_language: String,
    pub alternative_titles: Vec<AltTitle>,
    /// The films of the collection this one belongs to, title and year, in release order.
    pub collection: Vec<(String, Option<u16>)>,
}

/// One episode of a show.
#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    pub season: u32,
    pub number: u32,
    pub name: String,
    pub airdate: Option<Date>,
    pub runtime_mins: Option<u32>,
    /// False when `airdate` is `None`.
    pub aired: bool,
}

/// Where show names and episode lists come from.
#[async_trait::async_trait]
pub trait MetadataProvider: Send + Sync {
    /// Shows matching `title`, best first.
    async fn find_show(&self, title: &str, year: Option<u16>) -> Result<Vec<ShowMatch>>;
    async fn episodes(&self, show_id: u32, season: u32) -> Result<Vec<Episode>>;
    /// Seasons with at least one aired episode, ascending.
    async fn seasons(&self, show_id: u32) -> Result<Vec<u32>>;
    async fn latest_aired_season(&self, show_id: u32) -> Result<Option<u32>>;
    async fn other_names(&self, _show_id: u32, _name: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// Films matching `title`, best first. `Ok(None)`: this provider does not look up movies.
    /// `Ok(Some(vec![]))`: not found. `Err(_)`: unavailable.
    async fn find_movie(
        &self,
        _title: &str,
        _year: Option<u16>,
    ) -> Result<Option<Vec<MovieMatch>>> {
        Ok(None)
    }
    /// What is known about film `tmdb_id`. `Ok(None)`: this provider does not look up movies.
    async fn film_facts(&self, _tmdb_id: u32) -> Result<Option<FilmFacts>> {
        Ok(None)
    }
}

/// `title` in lower case with every run of non-alphanumeric characters one space, trimmed; with
/// `drop_the`, also without a leading `the `. How a request and TMDB's spelling are compared,
/// and, without `drop_the`, the words Easynews is searched for.
pub(crate) fn normalise_title(title: &str, drop_the: bool) -> String {
    let words = title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let skip = usize::from(drop_the && words.len() > 1 && words[0] == "the");
    words[skip..].join(" ")
}

/// What `Deps::production` uses: TV questions go to TVmaze, `find_movie` to TMDB. Without a
/// key `find_movie` fails, which the flow reports as `metadata unavailable`.
pub(crate) struct Providers {
    tvmaze: Tvmaze,
    tmdb: Option<Tmdb>,
}

impl Providers {
    pub(crate) fn new(tvmaze: Tvmaze, tmdb: Option<Tmdb>) -> Providers {
        Providers { tvmaze, tmdb }
    }
}

#[async_trait::async_trait]
impl MetadataProvider for Providers {
    async fn find_show(&self, title: &str, year: Option<u16>) -> Result<Vec<ShowMatch>> {
        self.tvmaze.find_show(title, year).await
    }

    async fn episodes(&self, show_id: u32, season: u32) -> Result<Vec<Episode>> {
        self.tvmaze.episodes(show_id, season).await
    }

    async fn seasons(&self, show_id: u32) -> Result<Vec<u32>> {
        self.tvmaze.seasons(show_id).await
    }

    async fn latest_aired_season(&self, show_id: u32) -> Result<Option<u32>> {
        self.tvmaze.latest_aired_season(show_id).await
    }

    async fn other_names(&self, show_id: u32, name: &str) -> Result<Vec<String>> {
        self.tvmaze.other_names(show_id, name).await
    }

    async fn find_movie(&self, title: &str, year: Option<u16>) -> Result<Option<Vec<MovieMatch>>> {
        match &self.tmdb {
            Some(tmdb) => tmdb.find_movie(title, year).await,
            None => Err(no_tmdb_key()),
        }
    }

    async fn film_facts(&self, tmdb_id: u32) -> Result<Option<FilmFacts>> {
        match &self.tmdb {
            Some(tmdb) => tmdb.film_facts(tmdb_id).await,
            None => Err(no_tmdb_key()),
        }
    }
}

fn no_tmdb_key() -> Error {
    Error::Metadata {
        message: "no TMDB API key is configured".to_owned(),
    }
}

/// Shown when TVmaze could not be asked or knew no such show.
pub const METADATA_UNAVAILABLE_BANNER: &str = "metadata unavailable: names from the request";

#[cfg(test)]
mod fd10 {
    use super::{Episode, MetadataProvider, Providers, ShowMatch, SystemCalendar, Tvmaze};
    use crate::error::Result;
    use std::sync::Arc;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct WithoutAliases;

    #[async_trait::async_trait]
    impl MetadataProvider for WithoutAliases {
        async fn find_show(&self, _: &str, _: Option<u16>) -> Result<Vec<ShowMatch>> {
            Ok(Vec::new())
        }
        async fn episodes(&self, _: u32, _: u32) -> Result<Vec<Episode>> {
            Ok(Vec::new())
        }
        async fn seasons(&self, _: u32) -> Result<Vec<u32>> {
            Ok(Vec::new())
        }
        async fn latest_aired_season(&self, _: u32) -> Result<Option<u32>> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn provider_without_alias_support_returns_no_names() -> Result<()> {
        assert!(WithoutAliases.other_names(475, "Sample").await?.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn providers_forward_alias_requests_to_tvmaze() -> Result<()> {
        let server = MockServer::start().await;
        Mock::given(path("/shows/475/akas"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"name": "First Alias"},
                {"name": "Second Alias"}
            ])))
            .expect(1)
            .mount(&server)
            .await;
        let providers = Providers::new(Tvmaze::new(&server.uri(), Arc::new(SystemCalendar))?, None);
        assert_eq!(
            providers.other_names(475, "Sample").await?,
            ["First Alias", "Second Alias"]
        );
        Ok(())
    }
}
