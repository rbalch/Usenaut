//! The release-name parser. A name is split into lower-cased tokens at anything that is not a
//! letter, digit, `'` or `+`; a single left-to-right scan recognises tags (some span several
//! tokens, such as `H.265` or `WEB-DL`); the title is whatever precedes the first tag.
//!
//! Names are untrusted data: nothing here interprets them beyond matching a closed
//! vocabulary, and no input can make the parser panic.

/// Normalised video codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Av1,
    Hevc,
    H264,
    Xvid,
}

impl Codec {
    pub fn as_str(self) -> &'static str {
        match self {
            Codec::Av1 => "av1",
            Codec::Hevc => "hevc",
            Codec::H264 => "h264",
            Codec::Xvid => "xvid",
        }
    }
}

/// Normalised release source. The last five are the blocked sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Remux,
    Bluray,
    WebDl,
    Webrip,
    Web,
    Hdtv,
    Dvd,
    Cam,
    Ts,
    Telesync,
    Telecine,
    Screener,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Remux => "remux",
            Source::Bluray => "bluray",
            Source::WebDl => "web-dl",
            Source::Webrip => "webrip",
            Source::Web => "web",
            Source::Hdtv => "hdtv",
            Source::Dvd => "dvd",
            Source::Cam => "cam",
            Source::Ts => "ts",
            Source::Telesync => "telesync",
            Source::Telecine => "telecine",
            Source::Screener => "screener",
        }
    }
}

/// What a release name says about itself. Every field is optional or empty: a name that says
/// nothing parses to the default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedName {
    /// Lower-case title words, joined by single spaces.
    pub title: Option<String>,
    pub year: Option<u16>,
    pub season: Option<u32>,
    /// Every episode the name covers: `S01E01E02` and `S01E01-E03` give several.
    pub episodes: Vec<u32>,
    /// A season with no episode, and not an extras release.
    pub season_pack: bool,
    /// An extras release (`S05P01.EXTRAS`, `S05_Data.Files_...`), never an episode.
    pub extras: bool,
    /// Height in pixels (`2160` for `2160p`).
    pub resolution: Option<u16>,
    pub codec: Option<Codec>,
    pub source: Option<Source>,
    pub hdr: Vec<String>,
    pub audio: Vec<String>,
    pub languages: Vec<String>,
    pub edition: Vec<String>,
    /// Lower-cased release group.
    pub group: Option<String>,
    pub is_sample: bool,
    /// No resolution, codec or source was found.
    pub bare: bool,
}

// --- tokens ---------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Tok {
    /// Lower-cased.
    text: String,
    /// As written, for the all-caps group test.
    orig: String,
    /// The separator before this token: `-` if its run holds a dash, else `_` if it holds an
    /// underscore, else a space.
    sep: char,
}

fn is_token_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '+'
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut dash, mut under) = (false, false);
    let mut sep = ' ';
    let mut flush = |cur: &mut String, sep: char| {
        if !cur.is_empty() {
            out.push(Tok {
                text: cur.to_lowercase(),
                orig: std::mem::take(cur),
                sep,
            });
        }
    };
    for c in s.chars() {
        if is_token_char(c) {
            if cur.is_empty() {
                sep = if dash {
                    '-'
                } else if under {
                    '_'
                } else {
                    ' '
                };
                dash = false;
                under = false;
            }
            cur.push(c);
        } else {
            flush(&mut cur, sep);
            dash |= c == '-';
            under |= c == '_';
        }
    }
    flush(&mut cur, sep);
    out
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|v| v == value) {
        list.push(value.to_owned());
    }
}

fn digits(s: &str, max_len: usize) -> Option<u32> {
    if s.is_empty() || s.len() > max_len || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

// --- season and episode tokens --------------------------------------------------------------

enum Se {
    /// `s01e02`, `s01e01e02`, `s04e02a`.
    Full(u32, Vec<u32>),
    /// `s05`.
    Season(u32),
    /// `s05p01`.
    Extras(u32),
    /// `s01d02`.
    Disc(u32),
    /// `e05`.
    Episode(u32),
}

fn parse_se(t: &str) -> Option<Se> {
    let b = t.as_bytes();
    if b.first() == Some(&b'e') {
        return digits(&t[1..], 3).map(Se::Episode);
    }
    if b.first() != Some(&b's') {
        return None;
    }
    let rest = &t[1..];
    let n = rest.bytes().take_while(u8::is_ascii_digit).count();
    let season = digits(&rest[..n], 3)?;
    let tail = &rest[n..];
    match tail.as_bytes().first() {
        None => Some(Se::Season(season)),
        Some(b'p') => digits(&tail[1..], 4).map(|_| Se::Extras(season)),
        Some(b'd') => digits(&tail[1..], 4).map(|_| Se::Disc(season)),
        Some(b'e') => {
            let mut eps = Vec::new();
            let mut rem = tail;
            while let Some(r) = rem.strip_prefix('e') {
                let dc = r.bytes().take_while(u8::is_ascii_digit).count();
                eps.push(digits(&r[..dc], 3)?);
                rem = &r[dc..];
                if rem.len() == 1 && matches!(rem.as_bytes()[0], b'a'..=b'c') {
                    rem = "";
                }
            }
            rem.is_empty().then_some(Se::Full(season, eps))
        }
        Some(_) => None,
    }
}

// --- the scan -------------------------------------------------------------------------------

#[derive(Default)]
struct Scan {
    /// A tag that is only ever a tag, never a title word (see `has_hard_tag_marker`).
    hard: bool,
    season: Option<u32>,
    episodes: Vec<u32>,
    extras: bool,
    resolution: Option<u16>,
    codec: Option<Codec>,
    source: Option<Source>,
    hdr: Vec<String>,
    audio: Vec<String>,
    languages: Vec<String>,
    edition: Vec<String>,
    /// Candidate years: token index and value.
    years: Vec<(usize, u16)>,
    /// Index of the first token that is a tag; the title stops there.
    first_marker: Option<usize>,
    /// One past the last token any recognised tag consumed.
    max_end: usize,
    /// One past the last token a codec or audio tag consumed.
    codec_audio_end: Option<usize>,
}

impl Scan {
    fn mark(&mut self, start: usize, end: usize) {
        self.first_marker = Some(self.first_marker.map_or(start, |m| m.min(start)));
        self.max_end = self.max_end.max(end);
    }

    /// A tag that cannot be a title word: season or episode, resolution, codec, audio, any
    /// source but a bare `web`, and the scene-only words (`TRUEFRENCH`, `MULTI`, `REPACK`...).
    fn has_hard_tag_marker(&self) -> bool {
        self.hard
            || self.season.is_some()
            || !self.episodes.is_empty()
            || self.resolution.is_some()
            || self.codec.is_some()
            || !self.audio.is_empty()
    }

    fn has_tag(&self) -> bool {
        self.resolution.is_some()
            || self.codec.is_some()
            || self.source.is_some()
            || !self.audio.is_empty()
    }

    fn set_source(&mut self, s: Source) {
        if s == Source::Remux || self.source.is_none() {
            self.source = Some(s);
        }
    }
}

fn is_single_digit(t: &Tok) -> bool {
    t.text.len() == 1 && t.text.as_bytes()[0].is_ascii_digit()
}

/// Consume up to two single-digit tokens (the `5 1` of `5.1`) after `at`; returns how many.
fn skip_channels(toks: &[Tok], at: usize) -> usize {
    toks[at.min(toks.len())..]
        .iter()
        .take(2)
        .take_while(|t| is_single_digit(t))
        .count()
}

/// An audio tag at `i`: its normalised name and how many tokens it spans.
fn audio_at(toks: &[Tok], i: usize) -> Option<(String, usize)> {
    let t = toks[i].text.as_str();
    match t {
        "atmos" | "mp3" => return Some((t.to_owned(), 1)),
        "truehd" => return Some((t.to_owned(), 1 + skip_channels(toks, i + 1))),
        "dts" => {
            if toks.get(i + 1).is_some_and(|n| n.text == "hd") {
                return match toks.get(i + 2).and_then(|n| n.text.strip_prefix("ma")) {
                    Some(ma) if ma.is_empty() || digits(ma, 1).is_some() => {
                        Some(("dts-hd.ma".to_owned(), 3 + skip_channels(toks, i + 3)))
                    }
                    _ => Some(("dts-hd".to_owned(), 2)),
                };
            }
            return Some((t.to_owned(), 1 + skip_channels(toks, i + 1)));
        }
        _ => {}
    }
    let split = t
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(t.len());
    let (alpha, rest) = t.split_at(split);
    match alpha {
        "ac" | "eac" if rest == "3" => Some((t.to_owned(), 1 + skip_channels(toks, i + 1))),
        "dd" | "ddp" | "aac" => {
            let plus = rest.starts_with('+');
            let num = rest.strip_prefix('+').unwrap_or(rest);
            if !num.is_empty() && digits(num, 2).is_none() {
                return None;
            }
            let base = if alpha == "dd" && plus { "ddp" } else { alpha };
            match num.len() {
                2 => Some((format!("{base}{}.{}", &num[..1], &num[1..]), 1)),
                1 => match toks.get(i + 1).filter(|n| is_single_digit(n)) {
                    Some(n) => Some((format!("{base}{num}.{}", n.text), 2)),
                    None => Some((format!("{base}{num}"), 1)),
                },
                _ => {
                    let pair = toks[i + 1..]
                        .iter()
                        .take(2)
                        .take_while(|n| is_single_digit(n));
                    let ch: Vec<&str> = pair.map(|n| n.text.as_str()).collect();
                    if ch.len() == 2 {
                        Some((format!("{base}{}.{}", ch[0], ch[1]), 3))
                    } else {
                        Some((base.to_owned(), 1))
                    }
                }
            }
        }
        _ => None,
    }
}

fn language_of(t: &str) -> Option<&'static str> {
    Some(match t {
        "multi" => "multi",
        "dual" => "dual",
        "dl" => "dl",
        "french" | "truefrench" | "vfi" | "vff" | "vf2" => "french",
        "italian" => "italian",
        "german" => "german",
        "polish" | "pldub" => "polish",
        "spanish" | "esp" => "spanish",
        "rus" => "rus",
        "nordic" => "nordic",
        "english" | "eng" => "english",
        "norwegian" => "norwegian",
        "danish" => "danish",
        "swedish" => "swedish",
        "dutch" => "dutch",
        "finnish" => "finnish",
        "portuguese" => "portuguese",
        _ => return None,
    })
}

fn hdr_of(t: &str) -> Option<&'static str> {
    Some(match t {
        "hdr" => "hdr",
        "hdr10" => "hdr10",
        "hdr10+" | "hdr10plus" => "hdr10+",
        "dv" | "dovi" => "dv",
        "hybrid" => "hybrid",
        _ => return None,
    })
}

fn edition_of(t: &str) -> Option<&'static str> {
    Some(match t {
        "proper" => "proper",
        "repack" => "repack",
        "remastered" => "remastered",
        "internal" => "internal",
        _ => return None,
    })
}

fn resolution_of(t: &str) -> Option<u16> {
    let h: u16 = t.strip_suffix('p')?.parse().ok()?;
    matches!(h, 2160 | 1080 | 720 | 576 | 480).then_some(h)
}

fn year_of(t: &str) -> Option<u16> {
    let y = digits(t, 4)?;
    ((1900..=2099).contains(&y)).then_some(y as u16)
}

/// A source tag at `i` and how many tokens it spans.
fn source_at(toks: &[Tok], i: usize) -> Option<(Source, usize)> {
    let next = toks.get(i + 1).map(|t| t.text.as_str());
    Some(match toks[i].text.as_str() {
        "remux" => (Source::Remux, 1),
        "bluray" | "bdrip" | "brrip" => (Source::Bluray, 1),
        "blu" if next == Some("ray") => (Source::Bluray, 2),
        "web" => match next {
            Some("dl") => (Source::WebDl, 2),
            Some("rip") => (Source::Webrip, 2),
            _ => (Source::Web, 1),
        },
        "webdl" => (Source::WebDl, 1),
        "webrip" => (Source::Webrip, 1),
        "hdtv" | "pdtv" => (Source::Hdtv, 1),
        "dvdrip" | "dvd" => (Source::Dvd, 1),
        "cam" | "hdcam" => (Source::Cam, 1),
        "ts" | "hdts" => (Source::Ts, 1),
        "telesync" => (Source::Telesync, 1),
        "tc" | "telecine" => (Source::Telecine, 1),
        "scr" | "screener" => (Source::Screener, 1),
        _ => return None,
    })
}

/// A codec tag at `i` and how many tokens it spans (`H.265` is two).
fn codec_at(toks: &[Tok], i: usize) -> Option<(Codec, usize)> {
    let t = toks[i].text.as_str();
    let next = toks.get(i + 1).map(|t| t.text.as_str());
    Some(match t {
        "av1" => (Codec::Av1, 1),
        "x265" | "h265" | "hevc" => (Codec::Hevc, 1),
        "x264" | "h264" | "avc" | "avc1" => (Codec::H264, 1),
        "xvid" | "divx" => (Codec::Xvid, 1),
        "h" | "x" if next == Some("265") => (Codec::Hevc, 2),
        "h" | "x" if next == Some("264") => (Codec::H264, 2),
        _ => return None,
    })
}

/// Episode tokens that follow a season or episode token. A dash before the next one makes a
/// range (`E01-E03`); anything else adds one episode. Returns the tokens consumed.
fn take_episodes(toks: &[Tok], from: usize, out: &mut Vec<u32>) -> usize {
    let mut j = from;
    while let Some(Se::Episode(e)) = toks.get(j).and_then(|t| parse_se(&t.text)) {
        match out.last().copied() {
            Some(last) if toks[j].sep == '-' && e > last && e - last <= 100 => {
                out.extend(last + 1..=e);
            }
            _ => out.push(e),
        }
        j += 1;
    }
    j - from
}

fn scan(toks: &[Tok]) -> Scan {
    scan_from(toks, 0)
}

/// Scan only the tokens from `start` on; earlier ones are left alone.
fn scan_from(toks: &[Tok], start: usize) -> Scan {
    let mut s = Scan::default();
    let mut i = start;
    while i < toks.len() {
        i += scan_one(&mut s, toks, i);
    }
    s
}

/// Is the token at `i` any kind of tag (season/episode, year or vocabulary)? Looked at without
/// recursing into season handling, so a long run of `S05_S05_...` cannot overflow the stack.
fn is_tag(toks: &[Tok], i: usize) -> bool {
    if parse_se(&toks[i].text).is_some() {
        return true;
    }
    let mut probe = Scan::default();
    scan_one(&mut probe, toks, i);
    probe.max_end > 0 || !probe.years.is_empty()
}

/// Look at the token at `i`; returns how many tokens it consumed (at least one).
fn scan_one(s: &mut Scan, toks: &[Tok], i: usize) -> usize {
    let t = toks[i].text.as_str();

    // Season and episode shapes are tags wherever they stand.
    if let Some(se) = parse_se(t) {
        let mut used = 1;
        match se {
            Se::Full(season, eps) => {
                s.season.get_or_insert(season);
                if s.episodes.is_empty() {
                    s.episodes = eps;
                }
                used += take_episodes(toks, i + 1, &mut s.episodes);
            }
            Se::Season(season) => {
                s.season.get_or_insert(season);
                // `S05_Data.Files_...`: a season followed by an underscore and a name, as
                // opposed to `Show_S05_1080p_WEB`, a season pack. (A following `E05` is its
                // own tag and sets the episode.)
                if toks.get(i + 1).is_some_and(|n| n.sep == '_') && !is_tag(toks, i + 1) {
                    s.extras = true;
                }
            }
            Se::Extras(season) => {
                s.season.get_or_insert(season);
                s.extras = true;
            }
            Se::Disc(season) => {
                s.season.get_or_insert(season);
            }
            Se::Episode(e) => {
                if s.episodes.is_empty() {
                    s.episodes.push(e);
                    used += take_episodes(toks, i + 1, &mut s.episodes);
                }
            }
        }
        s.mark(i, i + used);
        return used;
    }
    if t == "season"
        && let (Some(season), Some(word), Some(ep)) = (
            toks.get(i + 1).and_then(|n| digits(&n.text, 3)),
            toks.get(i + 2),
            toks.get(i + 3).and_then(|n| digits(&n.text, 3)),
        )
        && word.text == "episode"
    {
        s.season.get_or_insert(season);
        if s.episodes.is_empty() {
            s.episodes.push(ep);
        }
        s.mark(i, i + 4);
        return 4;
    }

    // Everything else is a tag only after the first token, so a title may begin with a word
    // that is also a tag (`Dual.Survival`).
    if i == 0 {
        return 1;
    }
    if let Some(y) = year_of(t) {
        s.years.push((i, y));
        return 1;
    }
    if let Some(h) = resolution_of(t) {
        s.resolution.get_or_insert(h);
        s.mark(i, i + 1);
        return 1;
    }
    if let Some((c, used)) = codec_at(toks, i) {
        s.codec.get_or_insert(c);
        s.mark(i, i + used);
        s.codec_audio_end = Some(i + used);
        return used;
    }
    if let Some((src, used)) = source_at(toks, i) {
        s.set_source(src);
        s.hard |= src != Source::Web;
        s.mark(i, i + used);
        return used;
    }
    if let Some((name, used)) = audio_at(toks, i) {
        push_unique(&mut s.audio, &name);
        s.mark(i, i + used);
        s.codec_audio_end = Some(i + used);
        return used;
    }
    if t == "latin" && toks.get(i + 1).is_some_and(|n| n.text == "spanish") {
        push_unique(&mut s.languages, "latin spanish");
        s.mark(i, i + 2);
        return 2;
    }
    if let Some(v) = hdr_of(t) {
        push_unique(&mut s.hdr, v);
        s.hard |= matches!(t, "hdr10" | "hdr10+" | "hdr10plus" | "dovi");
    } else if let Some(v) = language_of(t) {
        push_unique(&mut s.languages, v);
        s.hard |= matches!(
            t,
            "truefrench" | "vfi" | "vff" | "vf2" | "pldub" | "multi" | "dl"
        );
    } else if let Some(v) = edition_of(t) {
        push_unique(&mut s.edition, v);
        s.hard |= matches!(t, "remastered" | "repack" | "internal");
    } else if t == "extras" {
        s.extras = true;
    } else {
        return 1;
    }
    s.mark(i, i + 1);
    1
}

// --- group ----------------------------------------------------------------------------------

fn is_sep(c: char) -> bool {
    matches!(c, '-' | '.' | '_' | ' ')
}

/// Drop a trailing `[tag]`.
fn strip_bracket_tag(s: &str) -> &str {
    let s = s.trim_end();
    match (s.ends_with(']'), s.rfind('[')) {
        (true, Some(open)) => s[..open].trim_end(),
        _ => s,
    }
}

/// Drop a trailing sample marker (`-sample`, `.sample`). A leading `sample-` or a middle
/// `.sample-` needs no stripping: the group is read after the final dash either way.
fn strip_sample(s: &str) -> String {
    let mut s = s.to_owned();
    let lower = s.to_ascii_lowercase();
    if lower.ends_with("sample") && s[..s.len() - 6].ends_with(is_sep) {
        s.truncate(s.len() - 7);
    }
    s
}

fn is_all_caps_word(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && s.chars().any(|c| c.is_ascii_uppercase())
}

fn find_group(name: &str) -> Option<String> {
    let cleaned = strip_bracket_tag(&strip_sample(strip_bracket_tag(name))).to_owned();
    let toks = tokenize(&cleaned);
    let n = toks.len();
    if n == 0 {
        return None;
    }
    let full = scan(&toks);
    // A last token that is itself a tag (`WEB-DL`, `DTS-HD`) is never a group.
    if full.max_end >= n {
        return None;
    }
    if let Some(dash) = cleaned.rfind('-') {
        let (head, seg) = (&cleaned[..dash], &cleaned[dash + 1..]);
        if !seg.is_empty()
            && seg.bytes().all(|b| b.is_ascii_alphanumeric())
            && scan(&tokenize(head)).has_tag()
        {
            return Some(seg.to_ascii_lowercase());
        }
    }
    let last = &toks[n - 1];
    if is_all_caps_word(&last.orig) && scan(&toks[..n - 1]).codec_audio_end == Some(n - 1) {
        return Some(last.text.clone());
    }
    None
}

// --- parse ----------------------------------------------------------------------------------

/// Parse a release name (`fn`, no extension) into what it says about itself.
pub fn parse(name: &str) -> ParsedName {
    let mut toks = tokenize(name);
    let is_sample = toks.iter().any(|t| t.text == "sample");
    toks.retain(|t| t.text != "sample");
    let group = find_group(name);
    if let Some(g) = &group
        && let Some(pos) = toks.iter().rposition(|t| t.text == *g)
    {
        toks.remove(pos);
    }
    let mut s = scan(&toks);

    // The year: the last candidate before the first other tag, else the first after it. The
    // title stops at whichever comes first.
    let marker = s.first_marker.unwrap_or(toks.len());
    let year = s
        .years
        .iter()
        .rfind(|(i, _)| *i < marker)
        .or_else(|| s.years.first())
        .copied();
    // Words before the year that are only language, source, HDR, edition or extras words are
    // title words (`The.Italian.Job.2003`, `Charlottes.Web.2006`), not tags: forget them.
    if let Some((at, _)) = year
        && !scan(&toks[..at]).has_hard_tag_marker()
    {
        s = scan_from(&toks, at + 1);
    }
    let marker = s.first_marker.unwrap_or(toks.len());
    let title_end = year.map_or(marker, |(i, _)| i.min(marker));
    let words: Vec<&str> = toks[..title_end].iter().map(|t| t.text.as_str()).collect();
    let title = (!words.is_empty()).then(|| words.join(" "));

    s.episodes.sort_unstable();
    s.episodes.dedup();
    let season_pack = s.season.is_some() && s.episodes.is_empty() && !s.extras;
    let bare = s.resolution.is_none() && s.codec.is_none() && s.source.is_none();
    ParsedName {
        title,
        year: year.map(|(_, y)| y),
        season: s.season,
        episodes: s.episodes,
        season_pack,
        extras: s.extras,
        resolution: s.resolution,
        codec: s.codec,
        source: s.source,
        hdr: s.hdr,
        audio: s.audio,
        languages: s.languages,
        edition: s.edition,
        group,
        is_sample,
        bare,
    }
}

// --- title matching -------------------------------------------------------------------------

/// Lower-case alphanumeric words. An apostrophe splits (`Grey's` is `grey`, `s`), which the
/// run-together comparison in `title_matches` reads as `greys` all the same.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn without_leading_the(mut w: Vec<String>) -> Vec<String> {
    if w.first().is_some_and(|f| f == "the") {
        w.remove(0);
    }
    w
}

/// Does `name` begin with `canonical_title`? The words are compared at the start of the name,
/// case-insensitively, across any separators, with a leading "The" optional on both sides.
/// Words may be run together (`BABYLON5` is "Babylon 5") but never split mid-word, so
/// `Hotel.Babylon` and `Babylon.Berlin` are not "Babylon 5". With `year`, a year right after
/// the title that differs rules the name out; no year there is fine.
pub fn title_matches(name: &str, canonical_title: &str, year: Option<u16>) -> bool {
    match title_year(name, canonical_title) {
        Some(label) => match (year, label) {
            (Some(wanted), Some(found)) => wanted == found,
            _ => true,
        },
        None => false,
    }
}

/// Does `name` begin with `canonical_title` (as [`title_matches`] reads it)? `None` when it
/// does not; otherwise the year labelled right after the title, which is `Some(None)` when
/// there is none.
pub fn title_year(name: &str, canonical_title: &str) -> Option<Option<u16>> {
    let want = without_leading_the(words(canonical_title)).concat();
    if want.is_empty() {
        return None;
    }
    let got = without_leading_the(words(name));
    // Take whole words until they are as long as the title, then they must be equal.
    let mut acc = String::new();
    let mut used = 0;
    for w in &got {
        if acc.len() >= want.len() {
            break;
        }
        acc.push_str(w);
        used += 1;
    }
    if acc != want {
        return None;
    }
    Some(got.get(used).and_then(|w| year_of(w)))
}
