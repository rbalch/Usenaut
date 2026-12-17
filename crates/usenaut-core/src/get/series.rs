//! The seasons available for a matched show.

use crate::llm::LlmClient;
use std::{collections::BTreeSet, sync::Arc};

use super::season::{Searching, already_have};
use super::{Authorisation, SeasonSession, Usenaut};
use crate::error::{Error, Result};
use crate::history::History;
use crate::metadata::ShowMatch;
use crate::request::{ParsedRequest, Request, RequestKind, parse_request};

const SERIES_CONCURRENCY: usize = 3;
type RetainedSeasons = std::collections::BTreeMap<u32, crate::agent::SeasonEvidence>;

#[derive(Debug, Clone, PartialEq)]
pub struct SeasonRow {
    pub season: u32,
    pub aired: u32,
    pub found: u32,
    pub best: Option<u16>,
    pub have: u32,
    pub note: String,
}

#[derive(Clone)]
pub struct SeriesSession {
    pub show: ShowMatch,
    pub seasons: std::collections::BTreeMap<u32, SeasonSession>,
    pub rows: Vec<SeasonRow>,
    pub searched: Vec<String>,
    pub reason: String,
    pub banners: Vec<String>,
    pub(super) text: String,
    bar: crate::prefs::Bar,
    pub(super) incomplete: BTreeSet<u32>,
    pub bulk_requested: bool,
    pub(super) origin: Arc<()>,
    retained: RetainedSeasons,
    retained_rows: Vec<crate::agent::TvSearchPage>,
    parsed: ParsedRequest,
    llm: Option<Arc<dyn LlmClient>>,
}

impl std::fmt::Debug for SeriesSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeriesSession")
            .field("show", &self.show)
            .field("rows", &self.rows)
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

impl SeriesSession {
    pub fn from_season(season: &SeasonSession) -> Result<Self> {
        let show = season.show().ok_or_else(|| Error::Unsupported {
            what: "no show facts for this season".into(),
        })?;
        let mut series = Self::new(
            show.clone(),
            season.reading_reason().unwrap_or_default().to_owned(),
        );
        series.bar = season.bar;
        series.rows.push(SeasonRow {
            season: season.season,
            aired: count(season.aired().len()),
            found: count(season.rows_by_episode().len()),
            best: None,
            have: 0,
            note: String::new(),
        });
        if season.incomplete {
            series.incomplete.insert(season.season);
        }
        series.seasons.insert(season.season, season.clone());
        Ok(series)
    }

    pub fn bar(&self) -> crate::prefs::Bar {
        self.bar
    }

    pub fn new(show: ShowMatch, reason: String) -> Self {
        let text = show.name.clone();
        Self {
            show,
            seasons: Default::default(),
            incomplete: BTreeSet::new(),
            bar: crate::prefs::Bar::P1080,
            bulk_requested: false,
            origin: Arc::new(()),
            retained: Default::default(),
            retained_rows: Vec::new(),
            rows: Vec::new(),
            searched: Vec::new(),
            reason,
            banners: Vec::new(),
            parsed: ParsedRequest {
                request: parse_request(&text),
                latest_season: false,
                degraded: None,
                ignored_clause: None,
                notes: Vec::new(),
            },
            text,
            llm: None,
        }
    }

    pub fn ignored_clause(&self) -> Option<&str> {
        self.parsed.ignored_clause.as_deref()
    }

    pub fn searched_line(&self) -> Option<String> {
        let first = self.searched.first()?;
        let last = self.rows.last()?.season;
        Some(format!(
            "searched each season once: \"{first}\" … \"s{last:02}\""
        ))
    }
}

fn season_request(series: &SeriesSession, season: u32) -> Request {
    Request {
        title: series.show.name.clone(),
        kind: RequestKind::Season,
        season: Some(season),
        episodes: Vec::new(),
        ..series.parsed.request.clone()
    }
}

impl Usenaut {
    pub(super) async fn bulk_series_from_agent(
        &self,
        show: crate::agent::ShowFacts,
        reason: String,
        text: String,
        parsed: ParsedRequest,
        llm: Option<Arc<dyn LlmClient>>,
        mut dug: crate::agent::Dug,
    ) -> Result<SeriesSession> {
        let mut series = SeriesSession::new(show.show, reason);
        series.text = text;
        series.parsed = parsed;
        series.llm = llm;
        series.retained = std::mem::take(&mut dug.season_pages);
        series.retained_rows = std::mem::take(&mut dug.tv_pages);
        series.bulk_requested = true;
        self.scan_known_seasons(series, show.seasons).await
    }

    pub async fn start_series(&self, show: &ShowMatch, reason: String) -> Result<SeriesSession> {
        let mut series = SeriesSession::new(show.clone(), reason);
        series.llm = self.session_llm();
        self.scan_series(series).await
    }

    pub(super) async fn series_with_request(
        &self,
        show: ShowMatch,
        reason: String,
        text: String,
        parsed: ParsedRequest,
        llm: Option<Arc<dyn LlmClient>>,
    ) -> Result<SeriesSession> {
        let mut series = SeriesSession::new(show, reason);
        series.text = text;
        series.banners = crate::llm::banners(&parsed, None);
        series.parsed = parsed;
        series.llm = llm;
        self.scan_series(series).await
    }

    async fn scan_series(&self, series: SeriesSession) -> Result<SeriesSession> {
        let seasons = self.deps.metadata.seasons(series.show.tvmaze_id).await?;
        self.scan_known_seasons(series, seasons).await
    }

    async fn scan_known_seasons(
        &self,
        mut series: SeriesSession,
        mut seasons: Vec<u32>,
    ) -> Result<SeriesSession> {
        seasons.sort_unstable();
        seasons.dedup();
        series.bar = crate::rank::effective_bar(self.bar, &series.parsed.request, &self.prefs);
        let listed = if self.history.is_some() {
            Ok(None)
        } else {
            self.series_history_dir
                .as_deref()
                .map_or(Ok(None), History::open_existing)
        };
        let listed = match listed {
            Ok(history) => history,
            Err(error) => {
                series.banners.push(format!("history unavailable: {error}"));
                None
            }
        };
        let history = self.history.as_ref().or(listed.as_ref());
        // Work in small batches. Each future owns one season's metadata and all its pages.
        for batch in seasons.chunks(SERIES_CONCURRENCY) {
            let scan = |index: usize| {
                let season = batch.get(index).copied();
                let series = &series;
                async move {
                    match season {
                        Some(season) => self.scan_season(series, history, season).await.map(Some),
                        None => Ok(None),
                    }
                }
            };
            let (first, second, third) = tokio::join!(scan(0), scan(1), scan(2));
            for outcome in [first?, second?, third?].into_iter().flatten() {
                let (row, query, warning, snapshot) = outcome;
                if snapshot.incomplete {
                    series.incomplete.insert(row.season);
                }
                series.seasons.insert(row.season, snapshot);
                if let Some(warning) = warning
                    && !series.banners.contains(&warning)
                {
                    series.banners.push(warning);
                }
                series.searched.push(query);
                series.rows.push(row);
            }
        }
        if series.rows.iter().all(|row| row.aired == 0) && series.incomplete.is_empty() {
            return Err(Error::Unsupported {
                what: format!("{}: no season has aired yet", series.show.name),
            });
        }
        series.retained.clear();
        series.retained_rows.clear();
        Ok(series)
    }

    async fn scan_season(
        &self,
        series: &SeriesSession,
        history: Option<&History>,
        season: u32,
    ) -> Result<(SeasonRow, String, Option<String>, SeasonSession)> {
        let retained = series.retained.get(&season);
        let (episodes, metadata_failed) = match retained {
            Some(evidence) => (evidence.episodes.clone(), false),
            None => match self
                .deps
                .metadata
                .episodes(series.show.tvmaze_id, season)
                .await
            {
                Ok(episodes) => (episodes, false),
                Err(_) => (Vec::new(), true),
            },
        };
        let aired: Vec<_> = episodes
            .iter()
            .filter(|ep| ep.aired)
            .map(|ep| ep.number)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let runtime = episodes
            .iter()
            .filter(|ep| ep.aired)
            .filter_map(|ep| ep.runtime_mins)
            .min();
        let (have, warning) = match history.map(|h| {
            already_have(
                h,
                &series.show.name,
                series.show.premiered_year,
                season,
                &aired,
            )
        }) {
            Some(Ok(have)) => (have, None),
            Some(Err(warning)) => (Vec::new(), Some(format!("history unavailable: {warning}"))),
            None => (Vec::new(), None),
        };
        let query = format!("{} s{season:02}", series.show.name);
        let mut search = Searching::new(self, season_request(series, season), runtime, season);
        let mut row = SeasonRow {
            season,
            aired: count(aired.len()),
            found: 0,
            best: None,
            have: count(have.len()),
            note: "search failed".to_owned(),
        };
        if !metadata_failed {
            for page in series
                .retained_rows
                .iter()
                .filter(|page| page.season == season)
            {
                search.reuse_page(&page.source, page.only);
            }
        }
        let scanned = if metadata_failed {
            row.note = "episode metadata unavailable".into();
            search.incomplete = true;
            false
        } else if retained.is_some() {
            true
        } else {
            search.run(&query, None).await.is_ok()
        };
        if !scanned {
            search.incomplete = true;
        }
        let searched = scanned || !search.by_episode.is_empty();
        if searched {
            for (episode, rows) in &search.by_episode {
                if aired.binary_search(episode).is_err() {
                    search.unmapped_kept += rows.len();
                }
            }
            let top: Vec<_> = aired
                .iter()
                .filter_map(|episode| {
                    search
                        .by_episode
                        .get(episode)?
                        .first()
                        .map(|row| (episode, &row.candidate))
                })
                .collect();
            row.found = count(top.len());
            row.best = top
                .iter()
                .filter_map(|(_, candidate)| candidate.resolution)
                .max();
            row.note = if !top.is_empty() && top.iter().all(|(episode, _)| have.contains(episode)) {
                format!("you have all {}", row.found)
            } else if search.by_episode.is_empty()
                && search.unmapped_kept == 0
                && search
                    .dropped
                    .iter()
                    .any(|d| d.reasons.iter().any(|r| r == "sample"))
                && search.dropped.iter().all(|d| {
                    d.reasons
                        .iter()
                        .any(|r| matches!(r.as_str(), "sample" | "wrong episode" | "wrong season"))
                })
            {
                "samples only".to_owned()
            } else if search.rows == 0 {
                "nothing found".to_owned()
            } else if top.is_empty() && search.unmapped_kept > 0 {
                "kept rows, none a single episode".to_owned()
            } else if top.is_empty() {
                "nothing kept".to_owned()
            } else {
                let size: f64 = top.iter().map(|(_, candidate)| candidate.size_gib).sum();
                let mut langs = Vec::new();
                for (_, candidate) in top {
                    for lang in candidate.audio_langs.iter().flatten() {
                        if !langs.contains(&lang) {
                            langs.push(lang);
                        }
                    }
                }
                let text = format!("{size:.1} GiB");
                if langs.is_empty() {
                    text
                } else {
                    format!(
                        "{text} · {}",
                        langs
                            .into_iter()
                            .map(String::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            };
        }
        if row.note == "search failed" {
            search.incomplete = true;
        }
        search
            .by_episode
            .retain(|episode, _| aired.contains(episode));
        Ok((row, query, warning, search.snapshot(series, aired)))
    }

    pub async fn open_series_season(
        &self,
        series: &SeriesSession,
        season: u32,
    ) -> Result<SeasonSession> {
        self.open_series_result(series, season).await?.into_season()
    }

    pub async fn open_series_result(
        &self,
        series: &SeriesSession,
        season: u32,
    ) -> Result<super::Started> {
        if !series.rows.iter().any(|row| row.season == season) {
            return Err(Error::Unsupported {
                what: format!("no season {season} in {}", series.show.name),
            });
        }
        let parsed = ParsedRequest {
            request: season_request(series, season),
            ..series.parsed.clone()
        };
        self.start_season(
            &series.text,
            Authorisation::Asked,
            parsed,
            series.llm.clone(),
            Some((
                series.show.clone(),
                series.rows.iter().map(|row| row.season).collect(),
            )),
            crate::resolve::Resolved {
                reading: crate::resolve::Reading::Show {
                    show: series.show.clone(),
                },
                reason: series.reason.clone(),
            },
        )
        .await
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod fd10 {
    use super::{SeasonRow, SeriesSession, season_request};
    use crate::{metadata::ShowMatch, request::parse_request};

    #[test]
    fn season_requests_keep_the_canonical_title_and_series_reports_scanned_range() {
        let mut series = SeriesSession::new(
            ShowMatch {
                tvmaze_id: 1,
                name: "Canonical Show".into(),
                premiered_year: None,
                status: "Ended".into(),
            },
            "matched show".into(),
        );
        series.parsed.request = parse_request("Alternate Show");
        assert_eq!(season_request(&series, 9).title, "Canonical Show");
        assert_eq!(series.searched_line(), None);
        series.rows.push(SeasonRow {
            season: 9,
            aired: 10,
            found: 8,
            best: Some(1080),
            have: 3,
            note: String::new(),
        });
        series
            .searched
            .extend(["Canonical Show s01".into(), "Canonical Show s09".into()]);
        assert_eq!(
            series.searched_line().as_deref(),
            Some("searched each season once: \"Canonical Show s01\" … \"s09\"")
        );
        let debug = format!("{series:?}");
        for part in [
            "SeriesSession",
            "Canonical Show",
            "found: 8",
            "matched show",
        ] {
            assert!(debug.contains(part), "{debug}");
        }
    }

    #[tokio::test]
    async fn scans_reuse_only_pages_for_the_retained_season()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::agent::{SeasonEvidence, TvSearchPage};
        use crate::get::season::fd10::{app, row, source};
        use crate::metadata::Episode;

        let tmp = tempfile::tempdir()?;
        let app = app(&tmp)?;
        let mut series = SeriesSession::new(
            ShowMatch {
                tvmaze_id: 1,
                name: "Example Show".into(),
                premiered_year: None,
                status: "Ended".into(),
            },
            "fixture".into(),
        );
        for season in [1, 2] {
            series.retained.insert(
                season,
                SeasonEvidence {
                    episodes: vec![Episode {
                        season,
                        number: 2,
                        name: "Second".into(),
                        aired: true,
                        airdate: None,
                        runtime_mins: Some(60),
                    }],
                    whole_show_step: None,
                },
            );
        }
        series.retained_rows.push(TvSearchPage {
            season: 1,
            only: None,
            source: source("example show s01", false, 1, vec![row("S01E02")?])?,
        });
        series.retained_rows.push(TvSearchPage {
            season: 2,
            only: None,
            source: source("example show s02", false, 1, vec![row("S02E02")?])?,
        });
        let (first, _, _, session) = app.scan_season(&series, None, 1).await?;
        assert_eq!((first.found, session.searches), (1, 0));
        assert_eq!(
            session.rows_by_episode()[&2][0].candidate.row.hash,
            "S01E02"
        );
        series.retained.remove(&1);
        let (failed, _, _, session) = app.scan_season(&series, None, 1).await?;
        assert_eq!(failed.note, "episode metadata unavailable");
        assert!(session.rows_by_episode().is_empty());
        Ok(())
    }
}
