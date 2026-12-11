//! Show metadata: the names and episode lists a TV request is checked against.
//!
//! [`MetadataProvider`] is the one seam to TVmaze; tests substitute a fake. What a provider
//! says is untrusted text: it is shown through the adapter's `printable`, and never reaches
//! an LLM prompt outside the untrusted block.

pub mod tvmaze;

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::Result;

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
}

/// Shown when TVmaze could not be asked or knew no such show.
pub const METADATA_UNAVAILABLE_BANNER: &str = "metadata unavailable: names from the request";
