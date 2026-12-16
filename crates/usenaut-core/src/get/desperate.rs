use super::{PlannedEpisode, SeasonPlan, SeasonReport, SeasonSession, SeriesSession, Usenaut};
use crate::{
    download::{CancelHandle, ProgressSink},
    error::{Error, Result},
    history::{History, PickedBy},
    prefs::{Bar, VideoPrefs},
    rank::{Scored, grade},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Floor {
    P2160,
    P1080,
    P720,
    P480,
    Anything,
}

impl Floor {
    pub const ALL: [Self; 5] = [
        Self::P2160,
        Self::P1080,
        Self::P720,
        Self::P480,
        Self::Anything,
    ];

    pub fn default_for(_bar: Bar) -> usize {
        2
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::P2160 => "2160p",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P480 => "480p",
            Self::Anything => "anything",
        }
    }

    pub(crate) fn admits(self, row: &Scored) -> bool {
        let min = match self {
            Self::P2160 => 2160,
            Self::P1080 => 1080,
            Self::P720 => 720,
            Self::P480 => 480,
            Self::Anything => return true,
        };
        row.candidate.resolution.is_some_and(|height| height >= min)
    }
}

#[derive(Debug, Clone)]
pub struct DesperateSeason {
    pub season: u32,
    pub fetch: Vec<PlannedEpisode>,
    pub have: Vec<u32>,
    pub nothing: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DesperatePlan {
    pub seasons: Vec<DesperateSeason>,
    pub episodes: usize,
    pub bytes: u64,
    pub below_bar: usize,
    origin: Option<(std::sync::Arc<()>, Floor, Bar)>,
}

fn unavailable(what: impl Into<String>) -> Error {
    Error::Unsupported { what: what.into() }
}

impl DesperatePlan {
    pub fn build(
        series: &SeriesSession,
        floor: Floor,
        bar: Bar,
        prefs: &VideoPrefs,
        history: Option<&History>,
    ) -> Result<Self> {
        let history =
            history.ok_or_else(|| unavailable("history unavailable for bulk download"))?;
        if let Some(season) = series.incomplete.iter().next() {
            return Err(unavailable(format!(
                "s{season:02}: could not verify the full search"
            )));
        }
        let mut plan = Self {
            seasons: Vec::new(),
            episodes: 0,
            bytes: 0,
            below_bar: 0,
            origin: Some((series.origin.clone(), floor, bar)),
        };
        for row in &series.rows {
            let mut season = DesperateSeason {
                season: row.season,
                fetch: Vec::new(),
                have: Vec::new(),
                nothing: true,
            };
            if let Some(session) = series.seasons.get(&row.season) {
                season.have = session.bulk_have(history)?;
                let best = best_rows(session, floor);
                for (episode, scored) in best {
                    if season.have.contains(&episode) {
                        continue;
                    }
                    let candidate = scored.candidate.clone();
                    plan.episodes += 1;
                    plan.bytes = plan.bytes.saturating_add(candidate.row.raw_size);
                    plan.below_bar += usize::from(!grade(&candidate, prefs, None).meets(bar));
                    season.fetch.push(PlannedEpisode {
                        episode,
                        candidate,
                        from_primary: true,
                    });
                }
                season.nothing = season.fetch.is_empty() && season.have.is_empty();
            }
            plan.seasons.push(season);
        }
        Ok(plan)
    }

    fn matches(&self, other: &Self) -> bool {
        self.origin.as_ref().zip(other.origin.as_ref()).is_some_and(
            |((a, floor, bar), (b, other_floor, other_bar))| {
                std::sync::Arc::ptr_eq(a, b) && floor == other_floor && bar == other_bar
            },
        ) && self.episodes == other.episodes
            && self.bytes == other.bytes
            && self.below_bar == other.below_bar
            && self.seasons.len() == other.seasons.len()
            && self.seasons.iter().zip(&other.seasons).all(|(a, b)| {
                a.season == b.season
                    && a.have == b.have
                    && a.nothing == b.nothing
                    && a.fetch
                        .iter()
                        .map(|row| (row.episode, &row.candidate.row.hash))
                        .eq(b
                            .fetch
                            .iter()
                            .map(|row| (row.episode, &row.candidate.row.hash)))
            })
    }
}

fn best_rows(session: &SeasonSession, floor: Floor) -> Vec<(u32, &Scored)> {
    let mut eligible = Vec::new();
    let mut keys = BTreeMap::new();
    for &ep in session.aired() {
        let Some(rows) = session.rows_by_episode().get(&ep) else {
            continue;
        };
        let max = rows
            .iter()
            .filter(|row| floor.admits(row))
            .map(|row| row.score)
            .max();
        let rows = rows
            .iter()
            .filter(|row| floor.admits(row) && Some(row.score) == max)
            .collect::<Vec<_>>();
        for key in rows
            .iter()
            .map(|row| session.bulk_key(&row.candidate))
            .collect::<BTreeSet<_>>()
        {
            *keys.entry(key).or_insert(0usize) += 1;
        }
        eligible.push((ep, rows));
    }
    let primary = keys
        .iter()
        .max_by_key(|(key, count)| (**count, std::cmp::Reverse(*key)))
        .map(|(key, _)| key);
    eligible
        .into_iter()
        .filter_map(|(ep, rows)| {
            rows.into_iter()
                .min_by_key(|row| {
                    (
                        primary != Some(&session.bulk_key(&row.candidate)),
                        session.bulk_key(&row.candidate),
                        &row.candidate.row.hash,
                    )
                })
                .map(|row| (ep, row))
        })
        .collect()
}

pub fn floor_counts(
    series: &SeriesSession,
    bar: Bar,
    prefs: &VideoPrefs,
    history: Option<&History>,
) -> Result<Vec<(Floor, usize)>> {
    Floor::ALL
        .into_iter()
        .map(|floor| {
            DesperatePlan::build(series, floor, bar, prefs, history)
                .map(|plan| (floor, plan.episodes))
        })
        .collect()
}

pub struct DesperateApproval {
    seasons: Vec<(u32, SeasonSession)>,
    by: PickedBy,
}

impl Usenaut {
    pub fn bulk_audio(&self) -> String {
        match self.prefs.language.audio.as_slice() {
            [] => "any audio language".into(),
            languages => {
                let names = languages
                    .iter()
                    .map(|name| match name.as_str() {
                        "eng" | "en" => "English",
                        "fra" | "fre" | "fr" => "French",
                        "deu" | "ger" | "de" => "German",
                        "jpn" | "ja" => "Japanese",
                        "spa" | "es" => "Spanish",
                        _ => name,
                    })
                    .collect::<Vec<_>>()
                    .join(" or ");
                format!("{names} audio")
            }
        }
    }

    pub fn floor_counts(&self, series: &SeriesSession, bar: Bar) -> Result<Vec<(Floor, usize)>> {
        floor_counts(series, bar, &self.prefs, self.history.as_ref())
    }

    pub fn desperate_plan(
        &self,
        series: &SeriesSession,
        floor: Floor,
        bar: Bar,
    ) -> Result<DesperatePlan> {
        DesperatePlan::build(series, floor, bar, &self.prefs, self.history.as_ref())
    }

    pub fn confirm_desperate(
        &self,
        series: &SeriesSession,
        plan: &DesperatePlan,
        floor: Floor,
        by: PickedBy,
    ) -> Result<DesperateApproval> {
        if by != PickedBy::Typed {
            return Err(unavailable("bulk download needs a separate confirmation"));
        }
        let current = self.desperate_plan(series, floor, series.bar())?;
        if current.episodes == 0 || !plan.matches(&current) {
            return Err(unavailable("bulk download plan changed; review it again"));
        }
        let mut snapshots = Vec::new();
        for season in current.seasons {
            let Some(first) = season.fetch.first() else {
                continue;
            };
            let mut snapshot = series
                .seasons
                .get(&season.season)
                .ok_or_else(|| unavailable("missing bulk download source"))?
                .clone();
            snapshot.plans = vec![SeasonPlan {
                tier: 0,
                score_sum: 0,
                scored_rows: season.fetch.len(),
                primary_key: snapshot.bulk_key(&first.candidate),
                summary: format!("desperate · {}", floor.label()),
                episodes: season.fetch,
                missing: Vec::new(),
                already_have: season.have,
            }];
            snapshots.push((season.season, snapshot));
        }
        Ok(DesperateApproval {
            seasons: snapshots,
            by,
        })
    }

    pub async fn fetch_desperate(
        &self,
        approval: DesperateApproval,
        progress: ProgressSink,
        cancel: &CancelHandle,
    ) -> Result<Vec<(u32, SeasonReport)>> {
        let mut reports = Vec::new();
        let history = self
            .history
            .as_ref()
            .ok_or_else(|| unavailable("history unavailable for bulk download"))?;
        // Check the entire plan before writing. Recheck each season as it begins.
        for (_, session) in &approval.seasons {
            session.verify_bulk_history(history)?;
        }
        for (season, session) in approval.seasons {
            if cancel.is_cancelled() {
                break;
            }
            if let Err(error) = session.verify_bulk_history(history) {
                reports.push((
                    season,
                    SeasonReport {
                        episodes: Vec::new(),
                        interrupted: false,
                        history_warning: Some(error.to_string()),
                    },
                ));
                break;
            }
            let report = session
                .pick(0, approval.by, false, self, progress.clone(), cancel)
                .await?;
            let stop =
                report.interrupted || report.failed() > 0 || report.history_warning.is_some();
            reports.push((season, report));
            if stop {
                break;
            }
        }
        Ok(reports)
    }
}
