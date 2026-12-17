use super::*;
use crate::tui::desperate::{
    ConfirmOutcome, FloorOutcome, confirm_lines, draw_confirm, draw_floor, floor_label,
    on_confirm_key, on_floor_key,
};
use ratatui::crossterm::event::{self, Event};
use usenaut_core::{
    get::{DesperateApproval, Floor, SeriesSession},
    prefs::Bar,
};

pub(super) enum BulkResult {
    Back,
    Downloaded,
    Blocked(String),
}

pub(super) async fn choose(
    app: &Usenaut,
    series: &SeriesSession,
    ctx: &Ctx,
    on_screen: bool,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<BulkResult, Stop> {
    if !ctx.input_is_tty {
        return Ok(BulkResult::Back);
    }
    if on_screen {
        ctx.hidden_input.set(true);
    }
    let bar = series.bar();
    let counts = match app.floor_counts(series, bar) {
        Ok(counts) => counts,
        Err(error) => {
            return Ok(BulkResult::Blocked(printable(&error.to_string())));
        }
    };
    let result = if on_screen {
        let choice = screen(app, series, &counts, bar)?;
        ctx.hidden_input.set(true);
        choice
    } else {
        plain(app, series, &counts, bar, input, out)?.map(|approval| (approval, None))
    };
    let Some((approval, held)) = result else {
        return Ok(BulkResult::Back);
    };
    let reports = if let Some(held) = held {
        let title = "Going desperate".to_owned();
        let dock = DockHeader {
            command: dock_command(&ctx.typed),
            facts: None,
            segments: ctx.segments,
            rate_cap: ctx.rate_cap.clone(),
            landing: None,
        };
        with_progress_screen(
            held,
            title,
            dock,
            ctx,
            out,
            Waiting { bytes: &[], err },
            |sink| app.fetch_desperate(approval, sink, &ctx.cancel),
        )
        .await
    } else {
        with_progress(out, ctx.live, |sink| {
            app.fetch_desperate(approval, sink, &ctx.cancel)
        })
        .await
    }
    .map_err(Stop::from_error)?;
    for (season, report) in &reports {
        for line in report.lines() {
            let _ = writeln!(out, "s{season:02} {}", printable(&line));
        }
    }
    if ctx.cancel.is_cancelled() {
        return Err(Stop {
            code: INTERRUPTED,
            line: "interrupted — run the same command again to resume".into(),
        });
    }
    for (_, report) in &reports {
        season_exit(report)?;
        if let Some(warning) = &report.history_warning {
            return Err(Stop::failed(warning));
        }
    }
    Ok(BulkResult::Downloaded)
}

fn answer(input: &mut dyn BufRead, out: &mut dyn Write) -> Result<Option<String>, Stop> {
    out.flush().map_err(on_terminal)?;
    let mut line = String::new();
    let read = input.read_line(&mut line).map_err(on_terminal)?;
    Ok((read > 0).then(|| line.trim().to_owned()))
}

fn plain(
    app: &Usenaut,
    series: &SeriesSession,
    counts: &[(Floor, usize)],
    bar: Bar,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<Option<DesperateApproval>, Stop> {
    writeln!(out, "{}", printable(&app.bulk_audio())).map_err(on_terminal)?;
    let labels = counts
        .iter()
        .enumerate()
        .map(|(i, &(floor, count))| format!("{}) {}", i + 1, floor_label(floor, bar, count)))
        .collect::<Vec<_>>()
        .join("  ");
    let floor = loop {
        write!(out, "floor? {labels} ").map_err(on_terminal)?;
        let Some(reply) = answer(input, out)? else {
            return Ok(None);
        };
        if reply.eq_ignore_ascii_case("q") {
            return Ok(None);
        }
        if reply.is_empty() {
            break Floor::P720;
        }
        if let Some(floor) = reply
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| counts.get(n))
            .map(|&(floor, _)| floor)
        {
            break floor;
        }
    };
    let plan = app
        .desperate_plan(series, floor, bar)
        .map_err(Stop::from_error)?;
    for line in confirm_lines(&plan) {
        writeln!(out, "{line}").map_err(on_terminal)?;
    }
    if plan.episodes == 0 {
        return Ok(None);
    }
    let suffix = if plan.episodes == 1 { "" } else { "s" };
    write!(out, "get {} episode{suffix}? [y/N] ", plan.episodes).map_err(on_terminal)?;
    let yes = answer(input, out)?
        .is_some_and(|reply| matches!(reply.to_ascii_lowercase().as_str(), "y" | "yes"));
    if !yes {
        return Ok(None);
    }
    app.confirm_desperate(series, &plan, floor, PickedBy::Typed)
        .map(Some)
        .map_err(Stop::from_error)
}

fn screen(
    app: &Usenaut,
    series: &SeriesSession,
    counts: &[(Floor, usize)],
    bar: Bar,
) -> Result<Option<(DesperateApproval, Option<Held>)>, Stop> {
    let (mut terminal, guard) = enter_screen()?;
    let mut selected = Floor::default_for(bar);
    let audio = app.bulk_audio();
    drain_search_keys(read_pending_key)?;
    loop {
        let mut floor_readable = false;
        let floor_drawn = terminal
            .draw(|frame| floor_readable = draw_floor(frame, counts, bar, selected, &audio))
            .map_err(on_terminal)?
            .area;
        let Event::Key(key) = event::read().map_err(on_terminal)? else {
            continue;
        };
        if crate::tui::progress::is_ctrl_c(&key) {
            return Err(interrupted());
        }
        let floor = match on_floor_key(counts, selected, key) {
            FloorOutcome::Move(to) => {
                selected = to;
                continue;
            }
            FloorOutcome::Next(floor)
                if floor_readable
                    && terminal.size().map_err(on_terminal)? == floor_drawn.as_size() =>
            {
                floor
            }
            FloorOutcome::Next(_) => continue,
            FloorOutcome::Back => return Ok(None),
            FloorOutcome::Ignored => continue,
        };
        let plan = app
            .desperate_plan(series, floor, bar)
            .map_err(Stop::from_error)?;
        // Discard input queued while the floor was still on screen. Once a
        // confirmation is visible, check that it still fits on the current pane.
        drain_search_keys(read_pending_key)?;
        let mut first = true;
        let mut scroll = 0usize;
        loop {
            let mut view = Default::default();
            let drawn = terminal
                .draw(|frame| view = draw_confirm(frame, &plan, scroll))
                .map_err(on_terminal)?
                .area;
            if first {
                drain_search_keys(read_pending_key)?;
                first = false;
            }
            let Event::Key(key) = event::read().map_err(on_terminal)? else {
                continue;
            };
            if crate::tui::progress::is_ctrl_c(&key) {
                return Err(interrupted());
            }
            match key.code {
                event::KeyCode::Up | event::KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                    continue;
                }
                event::KeyCode::Down | event::KeyCode::Char('j') => {
                    scroll = (scroll + 1).min(view.last);
                    continue;
                }
                _ => {}
            }
            match on_confirm_key(&plan, key) {
                ConfirmOutcome::Back => {
                    drain_search_keys(read_pending_key)?;
                    break;
                }
                ConfirmOutcome::Go
                    if view.readable
                        && terminal.size().map_err(on_terminal)? == drawn.as_size() =>
                {
                    let approval = app
                        .confirm_desperate(series, &plan, floor, PickedBy::Typed)
                        .map_err(Stop::from_error)?;
                    return Ok(Some((
                        approval,
                        Some(Held {
                            terminal,
                            _screen: guard,
                        }),
                    )));
                }
                _ => {}
            }
        }
    }
}

fn interrupted() -> Stop {
    Stop {
        code: INTERRUPTED,
        line: "download choice interrupted".into(),
    }
}

#[cfg(test)]
mod fd09 {
    use super::*;

    #[test]
    fn an_empty_line_and_end_of_input_differ() {
        let mut input = "\n".as_bytes();
        let mut out = Vec::new();
        assert_eq!(
            answer(&mut input, &mut out).unwrap_or_else(|stop| panic!("{}", stop.line)),
            Some(String::new())
        );
        assert_eq!(
            answer(&mut input, &mut out).unwrap_or_else(|stop| panic!("{}", stop.line)),
            None
        );
    }
}
