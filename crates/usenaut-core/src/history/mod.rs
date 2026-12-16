//! History store (sqlite): what Usenaut downloaded, and why.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::config::OnClearWinner;
use crate::error::{Error, Result};
use crate::get::Authorisation;
use crate::metadata::normalise_title;

/// The sqlite-backed store.
pub struct History {
    conn: Mutex<Connection>,
}

/// What kind of media a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Movie,
    Tv,
}

/// How a pick was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickedBy {
    Typed,
    PickFlag,
    EnterOnPreselected,
    Auto,
}

/// One row of the shortlist as shown.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownRow {
    pub name: String,
    pub score: i32,
}

/// One choice: what was shown and what was picked.
#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceRecord {
    /// `YYYY-MM-DD HH:MM`, UTC.
    pub at: String,
    pub request: String,
    /// Every page shown, in rank order.
    pub shown: Vec<ShownRow>,
    /// Absolute, 0-based.
    pub picked_rank: usize,
    /// `picked_rank != 0`.
    pub overrode: bool,
    /// Usenaut's own #1.
    pub top: ShownRow,
    /// #1's score minus #2's.
    pub margin: Option<i32>,
    pub clear_winner: bool,
    pub on_clear_winner: OnClearWinner,
    pub authorisation: Authorisation,
    pub picked_by: PickedBy,
}

/// The user's answer to a suggestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    Rejected,
}

/// One finished download.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadRecord {
    pub at: String,
    /// `record_choice`'s id.
    pub choice: Option<i64>,
    pub kind: MediaKind,
    pub title: String,
    pub year: Option<u16>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub path: PathBuf,
    pub size: u64,
    pub release: String,
    pub group: Option<String>,
    pub score: i32,
    /// Score parts and the `= N total` line only.
    pub breakdown: Vec<String>,
}

/// An earlier download of the same thing.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviousDownload {
    pub at: String,
    pub path: PathBuf,
    pub release: String,
}

/// Why a file is on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Explanation {
    pub at: String,
    pub release: String,
    /// `None` without a linked choice.
    pub request: Option<String>,
    pub overrode: Option<bool>,
    pub breakdown: Vec<String>,
}

impl MediaKind {
    fn as_text(self) -> &'static str {
        match self {
            MediaKind::Movie => "movie",
            MediaKind::Tv => "tv",
        }
    }
}

impl Verdict {
    fn as_text(self) -> &'static str {
        match self {
            Verdict::Accepted => "accepted",
            Verdict::Rejected => "rejected",
        }
    }

    fn from_text(text: &str) -> Result<Verdict> {
        match text {
            "accepted" => Ok(Verdict::Accepted),
            "rejected" => Ok(Verdict::Rejected),
            other => Err(corrupt("verdict", other)),
        }
    }
}

impl PickedBy {
    fn as_text(self) -> &'static str {
        match self {
            PickedBy::Typed => "typed",
            PickedBy::PickFlag => "pick_flag",
            PickedBy::EnterOnPreselected => "enter_on_preselected",
            PickedBy::Auto => "auto",
        }
    }

    fn from_text(text: &str) -> Result<PickedBy> {
        match text {
            "typed" => Ok(PickedBy::Typed),
            "pick_flag" => Ok(PickedBy::PickFlag),
            "enter_on_preselected" => Ok(PickedBy::EnterOnPreselected),
            "auto" => Ok(PickedBy::Auto),
            other => Err(corrupt("picked_by", other)),
        }
    }
}

fn on_clear_winner_text(pref: OnClearWinner) -> &'static str {
    match pref {
        OnClearWinner::Ask => "ask",
        OnClearWinner::Auto => "auto",
    }
}

fn on_clear_winner_from_text(text: &str) -> Result<OnClearWinner> {
    match text {
        "ask" => Ok(OnClearWinner::Ask),
        "auto" => Ok(OnClearWinner::Auto),
        other => Err(corrupt("on_clear_winner", other)),
    }
}

fn authorisation_text(auth: Authorisation) -> &'static str {
    match auth {
        Authorisation::Asked => "asked",
        Authorisation::PreAuthorised => "pre_authorised",
    }
}

fn authorisation_from_text(text: &str) -> Result<Authorisation> {
    match text {
        "asked" => Ok(Authorisation::Asked),
        "pre_authorised" => Ok(Authorisation::PreAuthorised),
        other => Err(corrupt("authorisation", other)),
    }
}

fn corrupt(column: &str, value: &str) -> Error {
    Error::History {
        message: format!("history database: unknown {column} {value:?}"),
    }
}

fn db_error(e: rusqlite::Error) -> Error {
    Error::History {
        message: format!("history database: {e}"),
    }
}

fn json_error(e: serde_json::Error) -> Error {
    Error::History {
        message: format!("history database: {e}"),
    }
}

/// A count or size as sqlite's signed integer.
fn to_sql_int(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl History {
    /// Read an existing database without creating it or running migrations.
    pub fn open_existing(data_dir: &Path) -> Result<Option<History>> {
        let path = data_dir.join("history.sqlite");
        if !path.try_exists().map_err(|e| Error::History {
            message: e.to_string(),
        })? {
            return Ok(None);
        }
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(db_error)?;
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(db_error)?;
        Ok(Some(History {
            conn: Mutex::new(conn),
        }))
    }

    /// Open (creating it, and its parent directory, when missing) the database at `path`, and
    /// bring it to the current schema.
    pub fn open(path: &Path) -> Result<History> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| Error::History {
                message: format!("cannot create {}: {e}", parent.display()),
            })?;
        }
        let conn = Connection::open(path).map_err(db_error)?;
        // Another Usenaut process may be writing; wait for it rather than fail.
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(db_error)?;
        migrate(&conn)?;
        Ok(History {
            conn: Mutex::new(conn),
        })
    }

    /// Open `data_dir/history.sqlite`.
    pub fn open_in(data_dir: &Path) -> Result<History> {
        History::open(&data_dir.join("history.sqlite"))
    }

    fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| Error::History {
            message: "history database: lock poisoned".to_owned(),
        })
    }

    /// Record one choice; returns the id to link its download to.
    pub fn record_choice(&self, choice: &ChoiceRecord) -> Result<i64> {
        let shown = serde_json::Value::Array(
            choice
                .shown
                .iter()
                .map(|r| serde_json::json!({"name": r.name, "score": r.score}))
                .collect(),
        );
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO choices (at, request, shown, picked_rank, overrode, top_name, top_score, \
             margin, clear_winner, on_clear_winner, authorisation, picked_by) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                choice.at,
                choice.request,
                shown.to_string(),
                to_sql_int(choice.picked_rank as u64),
                choice.overrode,
                choice.top.name,
                choice.top.score,
                choice.margin,
                choice.clear_winner,
                on_clear_winner_text(choice.on_clear_winner),
                authorisation_text(choice.authorisation),
                choice.picked_by.as_text(),
            ],
        )
        .map_err(db_error)?;
        Ok(conn.last_insert_rowid())
    }

    /// Record one finished download.
    pub fn record_download(&self, download: &DownloadRecord) -> Result<()> {
        let breakdown = serde_json::to_string(&download.breakdown).map_err(json_error)?;
        self.conn()?
            .execute(
                "INSERT INTO downloads (at, kind, title, title_key, year, season, episode, path, \
                 size, release, grp, score, breakdown, choice_id) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    download.at,
                    download.kind.as_text(),
                    download.title,
                    download.title.to_lowercase(),
                    download.year,
                    download.season,
                    download.episode,
                    download.path.to_string_lossy(),
                    to_sql_int(download.size),
                    download.release,
                    download.group,
                    download.score,
                    breakdown,
                    download.choice,
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// The latest download of this title (compared as words, so case, punctuation, spacing
    /// and a leading "the" do not matter: `Matrix` is `The Matrix`), season and episode,
    /// whose year is within one of `year` or unknown on either side: a mistyped year is
    /// still the film, a remake decades apart is not.
    pub fn previous_download(
        &self,
        kind: MediaKind,
        title: &str,
        year: Option<u16>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> Result<Option<PreviousDownload>> {
        let wanted = normalise_title(title, true);
        let conn = self.conn()?;
        // SQL cannot read words or compare years loosely, so the rows of the kind, season
        // and episode are read newest first and compared here. Entries written before this
        // need no rewrite.
        let mut stmt = conn
            .prepare(
                "SELECT at, path, release, title, year FROM downloads \
                 WHERE kind = ?1 AND season IS ?2 AND episode IS ?3 ORDER BY id DESC",
            )
            .map_err(db_error)?;
        let mut rows = stmt
            .query(params![kind.as_text(), season, episode])
            .map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let stored: String = row.get(3).map_err(db_error)?;
            let stored_year: Option<i64> = row.get(4).map_err(db_error)?;
            let near = match (year, stored_year) {
                (Some(asked), Some(stored)) => (i64::from(asked) - stored).abs() <= 1,
                _ => true,
            };
            if near && normalise_title(&stored, true) == wanted {
                return Ok(Some(PreviousDownload {
                    at: row.get(0).map_err(db_error)?,
                    path: PathBuf::from(row.get::<_, String>(1).map_err(db_error)?),
                    release: row.get(2).map_err(db_error)?,
                }));
            }
        }
        Ok(None)
    }

    /// The `n` newest choices where the pick was not Usenaut's own #1, newest first.
    pub fn recent_overrides(&self, n: usize) -> Result<Vec<ChoiceRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT at, request, shown, picked_rank, overrode, top_name, top_score, margin, \
                 clear_winner, on_clear_winner, authorisation, picked_by \
                 FROM choices WHERE overrode = 1 ORDER BY id DESC LIMIT ?1",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(params![to_sql_int(n as u64)], |row| {
                Ok(RawChoice {
                    at: row.get(0)?,
                    request: row.get(1)?,
                    shown: row.get(2)?,
                    picked_rank: row.get(3)?,
                    overrode: row.get(4)?,
                    top_name: row.get(5)?,
                    top_score: row.get(6)?,
                    margin: row.get(7)?,
                    clear_winner: row.get(8)?,
                    on_clear_winner: row.get(9)?,
                    authorisation: row.get(10)?,
                    picked_by: row.get(11)?,
                })
            })
            .map_err(db_error)?;
        let mut choices = Vec::new();
        for raw in rows {
            choices.push(raw.map_err(db_error)?.into_record()?);
        }
        Ok(choices)
    }

    /// Remember the answer to the suggestion `key`; a key answered again takes the new answer.
    pub fn record_verdict(&self, key: &str, verdict: Verdict) -> Result<()> {
        self.conn()?
            .execute(
                "INSERT OR REPLACE INTO suggestions (key, verdict, at) VALUES (?1, ?2, ?3)",
                params![key, verdict.as_text(), now_utc()],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// Every answered suggestion: key, verdict and the `YYYY-MM-DD HH:MM` it was answered.
    pub fn verdicts(&self) -> Result<Vec<(String, Verdict, String)>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT key, verdict, at FROM suggestions ORDER BY at, key")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(db_error)?;
        let mut verdicts = Vec::new();
        for row in rows {
            let (key, verdict, at) = row.map_err(db_error)?;
            verdicts.push((key, Verdict::from_text(&verdict)?, at));
        }
        Ok(verdicts)
    }

    /// Why the file at exactly `path` is there, if Usenaut put it there.
    pub fn explain(&self, path: &Path) -> Result<Option<Explanation>> {
        let found = self
            .conn()?
            .query_row(
                "SELECT d.at, d.release, d.breakdown, c.request, c.overrode \
                 FROM downloads d LEFT JOIN choices c ON c.id = d.choice_id \
                 WHERE d.path = ?1 ORDER BY d.id DESC LIMIT 1",
                params![path.to_string_lossy()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<bool>>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(db_error)?;
        let Some((at, release, breakdown, request, overrode)) = found else {
            return Ok(None);
        };
        Ok(Some(Explanation {
            at,
            release,
            request,
            overrode,
            breakdown: serde_json::from_str(&breakdown).map_err(json_error)?,
        }))
    }
}

/// A `choices` row as sqlite hands it over.
struct RawChoice {
    at: String,
    request: String,
    shown: String,
    picked_rank: i64,
    overrode: bool,
    top_name: String,
    top_score: i32,
    margin: Option<i32>,
    clear_winner: bool,
    on_clear_winner: String,
    authorisation: String,
    picked_by: String,
}

impl RawChoice {
    fn into_record(self) -> Result<ChoiceRecord> {
        let shown: Vec<serde_json::Value> =
            serde_json::from_str(&self.shown).map_err(json_error)?;
        let shown = shown
            .iter()
            .map(|row| {
                Ok(ShownRow {
                    name: row["name"]
                        .as_str()
                        .ok_or_else(|| corrupt("shown", "name"))?
                        .to_owned(),
                    score: row["score"]
                        .as_i64()
                        .and_then(|s| i32::try_from(s).ok())
                        .ok_or_else(|| corrupt("shown", "score"))?,
                })
            })
            .collect::<Result<Vec<ShownRow>>>()?;
        Ok(ChoiceRecord {
            at: self.at,
            request: self.request,
            shown,
            picked_rank: usize::try_from(self.picked_rank)
                .map_err(|_| corrupt("picked_rank", &self.picked_rank.to_string()))?,
            overrode: self.overrode,
            top: ShownRow {
                name: self.top_name,
                score: self.top_score,
            },
            margin: self.margin,
            clear_winner: self.clear_winner,
            on_clear_winner: on_clear_winner_from_text(&self.on_clear_winner)?,
            authorisation: authorisation_from_text(&self.authorisation)?,
            picked_by: PickedBy::from_text(&self.picked_by)?,
        })
    }
}

/// The schema version this build writes.
const SCHEMA_VERSION: i64 = 2;

/// The parts of the schema file, split at its `-- @@ version N` lines, as `(N, sql)`. The
/// numbers must run 1, 2, 3, ... and end at [`SCHEMA_VERSION`]: a marker that is not a number,
/// is out of order, or is missing is an error, never SQL quietly left unrun.
fn schema_parts(text: &str) -> Result<Vec<(i64, &str)>> {
    let broken = |what: String| Error::History {
        message: format!("history schema: {what}"),
    };
    let mut parts = Vec::new();
    for part in text.split("-- @@ version ").skip(1) {
        let (number, sql) = part.split_once('\n').unwrap_or((part, ""));
        let n: i64 = number.trim().parse().map_err(|_| {
            broken(format!(
                "version marker {:?} is not a number",
                number.trim()
            ))
        })?;
        let expected = parts.len() as i64 + 1;
        if n != expected {
            return Err(broken(format!("version {n} where {expected} was expected")));
        }
        parts.push((n, sql));
    }
    if parts.len() as i64 != SCHEMA_VERSION {
        return Err(broken(format!(
            "{} parts for schema version {SCHEMA_VERSION}",
            parts.len()
        )));
    }
    Ok(parts)
}

/// Bring `conn` to [`SCHEMA_VERSION`]. A database already there is left alone; one from a
/// newer Usenaut is refused rather than misread.
fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(db_error)?;
    if version > SCHEMA_VERSION {
        return Err(Error::History {
            message: format!(
                "history database is from a newer usenaut (schema {version}, this one reads \
                 {SCHEMA_VERSION})"
            ),
        });
    }
    if version < SCHEMA_VERSION {
        // The schema file holds one part per version, split at its `-- @@ version N` lines;
        // run the parts this database lacks, in one transaction, so a failure part way leaves
        // no half-made schema behind.
        let mut script = String::from("BEGIN;\n");
        for (number, sql) in schema_parts(include_str!("schema.sql"))? {
            if number > version {
                script.push_str(sql);
                script.push('\n');
            }
        }
        script.push_str(&format!("PRAGMA user_version = {SCHEMA_VERSION};\nCOMMIT;"));
        conn.execute_batch(&script).map_err(db_error)?;
    }
    Ok(())
}

/// `YYYY-MM-DD HH:MM` in UTC for `secs` since the Unix epoch.
pub(crate) fn format_utc(secs: u64) -> String {
    let days = secs / 86_400;
    let minute_of_day = secs % 86_400 / 60;
    // Civil date from a day count (days since 1970-01-01), after Howard Hinnant.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        minute_of_day / 60,
        minute_of_day % 60
    )
}

/// Now, as [`format_utc`] writes it.
pub(crate) fn now_utc() -> String {
    // A clock before 1970 is a broken clock; the epoch is as good a stamp as any.
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_utc(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_stamps_are_civil_dates_to_the_minute() {
        assert_eq!(format_utc(0), "1970-01-01 00:00");
        assert_eq!(format_utc(59), "1970-01-01 00:00");
        assert_eq!(format_utc(60), "1970-01-01 00:01");
        assert_eq!(format_utc(86_399), "1970-01-01 23:59");
        assert_eq!(format_utc(86_400), "1970-01-02 00:00");
        // Leap day, the end of a leap year, and a century that is not a leap year.
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00");
        assert_eq!(format_utc(1_709_210_096), "2024-02-29 12:34");
        assert_eq!(format_utc(1_735_689_540), "2024-12-31 23:59");
        assert_eq!(format_utc(4_107_542_400), "2100-03-01 00:00");
        assert_eq!(format_utc(1_765_359_000), "2025-12-10 09:30");
    }

    #[test]
    fn a_database_from_a_newer_usenaut_is_refused()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("history.sqlite");
        Connection::open(&path)?.execute_batch("PRAGMA user_version = 3")?;
        let err = History::open(&path).err().ok_or("opened")?;
        assert!(err.to_string().contains("newer usenaut"), "{err}");
        Ok(())
    }

    #[test]
    fn the_schema_file_holds_exactly_the_parts_one_to_the_current_version() -> Result<()> {
        let numbers: Vec<i64> = schema_parts(include_str!("schema.sql"))?
            .iter()
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(numbers, (1..=SCHEMA_VERSION).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn a_marker_that_is_not_a_number_or_out_of_sequence_is_an_error() {
        assert!(schema_parts("-- @@ version one\nSELECT 1;").is_err());
        // Skipping the bad marker would leave a right count: only the parse check fails this.
        assert!(
            schema_parts("-- @@ version 1\nA;\n-- @@ version one\nB;\n-- @@ version 2\nC;")
                .is_err()
        );
        assert!(schema_parts("-- @@ version 1\nA;\n-- @@ version 3\nB;").is_err());
        assert!(schema_parts("-- @@ version 2\nA;").is_err());
        // One part where the current version needs two.
        assert!(schema_parts("-- @@ version 1\nA;").is_err());
    }

    #[test]
    fn the_stored_text_forms_round_trip() -> Result<()> {
        for by in [
            PickedBy::Typed,
            PickedBy::PickFlag,
            PickedBy::EnterOnPreselected,
            PickedBy::Auto,
        ] {
            assert_eq!(PickedBy::from_text(by.as_text())?, by);
        }
        assert!(PickedBy::from_text("nonsense").is_err());
        assert!(on_clear_winner_from_text("nonsense").is_err());
        assert!(authorisation_from_text("nonsense").is_err());
        assert_eq!(MediaKind::Movie.as_text(), "movie");
        assert_eq!(MediaKind::Tv.as_text(), "tv");
        Ok(())
    }
}
