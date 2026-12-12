//! Plex-style names for downloads: the template rendered under the downloads directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::download::numbered;
use crate::easynews::Row;
use crate::release::{parse, title_matches};

/// Where a download goes: its directory, and the file name inside it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Target {
    pub dir: PathBuf,
    pub file: String,
}

/// `dune part two` as `Dune Part Two`: each word's first letter in capitals.
pub(super) fn title_case(title: &str) -> String {
    title
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// The most common parsed year among the rows whose name begins with `title` (any year),
/// whatever else is wrong with them: samples and rejects still say when the film is from.
/// A tie goes to the earlier year.
pub(super) fn common_year(rows: &[Row], title: &str) -> Option<u16> {
    let mut counts: BTreeMap<u16, usize> = BTreeMap::new();
    for row in rows {
        if title_matches(&row.name, title, None)
            && let Some(year) = parse(&row.name).year
        {
            *counts.entry(year).or_default() += 1;
        }
    }
    let mut best: Option<(u16, usize)> = None;
    for (year, n) in counts {
        if best.is_none_or(|(_, most)| n > most) {
            best = Some((year, n));
        }
    }
    best.map(|(year, _)| year)
}

/// A value that is safe as part of a path: no separators, no control characters, `:` as
/// ` -`, and no leading dots.
pub(super) fn sanitise(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '/' => {}
            ':' => out.push_str(" -"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "Untitled".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// `template` with `{title}`, `{year}` and `{ext}` replaced in one pass, so a value is never
/// read as a placeholder. Other braces stay as they are.
fn render(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        match values
            .iter()
            .find(|(name, _)| after.starts_with(&format!("{{{name}}}")))
        {
            Some((name, value)) => {
                out.push_str(value);
                rest = &after[name.len() + 2..];
            }
            None => {
                out.push('{');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The directory and file name for a movie under `root`. With no year, ` ({year})` is left
/// out of the template.
pub(super) fn movie_target(
    template: &str,
    root: &Path,
    title: &str,
    year: Option<u16>,
    extension: &str,
) -> Target {
    place(
        template,
        root,
        year,
        extension,
        &[("title", &sanitise(title))],
    )
}

/// The directory and file name for one TV episode under `root`. With no year, every
/// ` ({year})` is left out of the template.
pub(super) fn tv_target(
    template: &str,
    root: &Path,
    show: &str,
    year: Option<u16>,
    episode: (u32, u32),
    extension: &str,
) -> Target {
    let (season, number) = episode;
    place(
        template,
        root,
        year,
        extension,
        &[
            ("show", &sanitise(show)),
            ("season:02", &format!("{season:02}")),
            ("season", &season.to_string()),
            ("episode:02", &format!("{number:02}")),
            ("episode", &number.to_string()),
        ],
    )
}

/// `template` rendered with `values` plus the year and extension, split at its last `/`.
fn place(
    template: &str,
    root: &Path,
    year: Option<u16>,
    extension: &str,
    values: &[(&str, &str)],
) -> Target {
    let template = match year {
        Some(_) => template.to_owned(),
        None => template.replace(" ({year})", ""),
    };
    let ext: String = extension
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let year_text = year.map(|y| y.to_string()).unwrap_or_default();
    let mut all: Vec<(&str, &str)> = values.to_vec();
    all.push(("year", &year_text));
    all.push(("ext", &ext));
    let rendered = render(&template, &all);
    match rendered.rsplit_once('/') {
        Some((dir, file)) => Target {
            dir: root.join(dir),
            file: file.to_owned(),
        },
        None => Target {
            dir: root.to_path_buf(),
            file: rendered,
        },
    }
}

/// `file` if it is not in `dir`, else the first of `name (2).ext`,
/// `name (3).ext`, ... that is free.
pub(super) fn unused_name(dir: &Path, file: &str) -> String {
    let mut n = 1_u32;
    loop {
        let candidate = numbered(file, n);
        if !dir.join(&candidate).exists() {
            return candidate;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str) -> Result<Row, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "hash": name, "fn": name, "extension": ".mkv", "rawSize": 1, "sig": "s"
        }))
    }

    fn rows(names: &[&str]) -> Result<Vec<Row>, serde_json::Error> {
        names.iter().map(|n| row(n)).collect()
    }

    #[test]
    fn the_most_common_year_wins_even_when_it_is_the_later_one() -> Result<(), serde_json::Error> {
        let r = rows(&[
            "dune.part.two.2023.1080p",
            "dune.part.two.2024.720p",
            "dune.part.two.2024.2160p",
            "dune.part.two.2024.480p",
        ])?;
        assert_eq!(common_year(&r, "dune part two"), Some(2024));
        Ok(())
    }

    #[test]
    fn a_tie_goes_to_the_earlier_year_and_other_titles_do_not_vote() -> Result<(), serde_json::Error>
    {
        let r = rows(&[
            "dune.part.two.2024.1080p",
            "dune.part.two.2023.1080p",
            "something.else.entirely.1999.1080p",
            "something.else.entirely.1999.720p",
        ])?;
        assert_eq!(common_year(&r, "dune part two"), Some(2023));
        assert_eq!(common_year(&r, "no such title"), None);
        Ok(())
    }

    #[test]
    fn sanitising_drops_separators_and_control_characters_and_turns_colons_into_dashes() {
        assert_eq!(sanitise("Dune: Part Two"), "Dune - Part Two");
        assert_eq!(sanitise("a/b"), "ab");
        assert_eq!(sanitise("a\u{0}b\u{7}c\nd"), "abcd");
        assert_eq!(sanitise("..hidden"), "hidden");
        assert_eq!(sanitise("../.."), "Untitled");
        assert_eq!(sanitise("  "), "Untitled");
        for dots in ["..", ". ..", ".", " . ", ". . ."] {
            assert_eq!(sanitise(dots), "Untitled", "{dots:?}");
        }
        assert_eq!(sanitise(" .Dune. "), "Dune");
    }

    #[test]
    fn a_value_that_looks_like_a_placeholder_is_not_expanded() {
        let t = movie_target(
            "{title}/{title}.{ext}",
            Path::new("/r"),
            "{ext}",
            None,
            ".mkv",
        );
        assert_eq!(t.dir, Path::new("/r/{ext}"));
        assert_eq!(t.file, "{ext}.mkv");
    }

    #[test]
    fn the_extension_keeps_only_letters_and_digits() {
        let t = movie_target("{title}.{ext}", Path::new("/r"), "x", None, ".m/kv\u{0}");
        assert_eq!(t.file, "x.mkv");
    }

    #[test]
    fn a_taken_name_gets_the_first_free_number_before_the_extension() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(unused_name(dir.path(), "A (2024).mkv"), "A (2024).mkv");
        std::fs::write(dir.path().join("A (2024).mkv"), "")?;
        assert_eq!(unused_name(dir.path(), "A (2024).mkv"), "A (2024) (2).mkv");
        std::fs::write(dir.path().join("A (2024) (2).mkv"), "")?;
        assert_eq!(unused_name(dir.path(), "A (2024).mkv"), "A (2024) (3).mkv");
        Ok(())
    }

    #[test]
    fn a_name_with_no_extension_or_only_a_leading_dot_is_numbered_at_the_end() -> std::io::Result<()>
    {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("plain"), "")?;
        std::fs::write(dir.path().join(".hidden"), "")?;
        assert_eq!(unused_name(dir.path(), "plain"), "plain (2)");
        // A leftover `.part` does not take a name: the download replaces it.
        std::fs::write(dir.path().join("fresh.mkv.part"), "")?;
        assert_eq!(unused_name(dir.path(), "fresh.mkv"), "fresh.mkv");
        assert_eq!(unused_name(dir.path(), ".hidden"), ".hidden (2)");
        Ok(())
    }

    const TV_TEMPLATE: &str =
        "{show} ({year})/Season {season:02}/{show} ({year}) - s{season:02}e{episode:02}.{ext}";

    #[test]
    fn a_tv_name_fills_show_year_season_and_episode_with_two_digits() {
        let t = tv_target(
            TV_TEMPLATE,
            Path::new("/r"),
            "Babylon 5",
            Some(1993),
            (3, 1),
            ".mkv",
        );
        assert_eq!(t.dir, Path::new("/r/Babylon 5 (1993)/Season 03"));
        assert_eq!(t.file, "Babylon 5 (1993) - s03e01.mkv");
        let t = tv_target(
            TV_TEMPLATE,
            Path::new("/r"),
            "X",
            Some(2020),
            (12, 104),
            ".avi",
        );
        assert_eq!(t.dir, Path::new("/r/X (2020)/Season 12"));
        assert_eq!(t.file, "X (2020) - s12e104.avi");
    }

    #[test]
    fn with_no_year_every_year_group_leaves_the_template() {
        let t = tv_target(
            TV_TEMPLATE,
            Path::new("/r"),
            "Babylon 5",
            None,
            (3, 1),
            ".mkv",
        );
        assert_eq!(t.dir, Path::new("/r/Babylon 5/Season 03"));
        assert_eq!(t.file, "Babylon 5 - s03e01.mkv");
    }

    #[test]
    fn an_unpadded_season_and_episode_placeholder_is_filled_too() {
        let t = tv_target(
            "{show}/S{season}/E{episode}.{ext}",
            Path::new("/r"),
            "A",
            None,
            (3, 1),
            ".mkv",
        );
        assert_eq!(t.dir, Path::new("/r/A/S3"));
        assert_eq!(t.file, "E1.mkv");
    }

    #[test]
    fn a_show_name_is_sanitised_and_never_read_as_a_placeholder() {
        let t = tv_target(
            TV_TEMPLATE,
            Path::new("/r"),
            "{season}: ../x\u{7}",
            Some(1),
            (1, 2),
            ".mkv",
        );
        assert_eq!(t.dir, Path::new("/r/{season} - ..x (1)/Season 01"));
        assert_eq!(t.file, "{season} - ..x (1) - s01e02.mkv");
    }

    #[test]
    fn title_case_capitalises_each_word_and_leaves_the_rest() {
        assert_eq!(title_case("dune  part two"), "Dune Part Two");
        assert_eq!(title_case("babylon 5"), "Babylon 5");
        assert_eq!(title_case(""), "");
    }
}
