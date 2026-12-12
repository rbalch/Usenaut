# Easynews members-site API (reverse-engineered)

Status: researched 2026-12-09 from open-source clients and one live capture session
with the owner's account (OK given during planning). Easynews does not document this
API. Anything marked *unverified* has not been observed live.

Primary prior art: `leancode/easynews-nzb` (Rust; `app/src/easynews.rs`,
`app/src/models.rs`, `docs/DESIGN.md`, live-verified 2026-09-30). Corroborated by the
Stremio add-ons (`sleeyax/stremio-easynews-addon`, `panteLx/easynews-plus-plus`),
Umbrella's Kodi resolver and MediaFusion.

Scrubbed fixtures from the live capture are in
[`easynews-api/fixtures/`](easynews-api/fixtures/). `sid` and every `sig` have been
replaced with `SCRUBBED-*` placeholders. The searches used `safeO=0`, so some junk
results have adult titles. That is realistic noise, and it is left in on purpose.

## Search

```
GET https://members.easynews.com/2.0/search/solr-search/advanced
Authorization: Basic <user:pass>
User-Agent: <always send one>
```

| Param | Value used | Meaning |
|---|---|---|
| `gps` | the query | Keywords, matched against filename and subject. **Stemmed and fuzzy.** Live probe 2026-12-11: a `:` anywhere gets an HTTP 200 with an empty body, and a `?` gets zero rows. Usenaut sends no special characters (apostrophes deleted, every other non-alphanumeric a space); stripping cost nothing, since `S.W.A.T.` and `S W A T` return the same rows, `Greys Anatomy` finds `Greys.Anatomy.*`, and `Marvels Agents of S.H.I.E.L.D.` finds `Marvel's …`. |
| `fty[]` | `VIDEO` / `AUDIO` / `ARCHIVE` | File type. Always set it; without it, archives bury videos. |
| `fex` | `m4v,3gp,mov,divx,xvid,wmv,avi,mpg,mpeg,mp4,mkv,avc,flv,webm` | Extension filter (video). |
| `pno`, `pby` | `1`…, `250` | 1-based page and page size. 250 works. |
| `s1`, `s1d` | `relevance`, `-` | Sort key and direction. Also `dsize`, `dtime`, `nsubject`, `nrfile`. Up to `s3`. |
| `st`, `sb`, `spamf`, `u`, `gx`, `sS`, `safeO` | `adv`, `1`, `1`, `1`, `1`, `3`, `0` | Copied by every client. `sS=3` returns JSON. The meaning of the others is *unverified*. |

- **Response:** JSON, served with `Content-Type: text/html`. Never branch on the content
  type; try to parse the JSON. A body starting with `<` is a login page, which means an
  auth failure.
- **Timing:** latency observed was 0.5–1.3 s, and about 9.5 s for a wildcard query.
  Throttle to at most 1 search per second. Use a 30 s timeout.
- **Status codes:** 401 or 403 mean bad credentials.

### Top-level fields

`sid` (secret), `results` (total), `numPages`, `page`, `perPage` (a string),
`returned`, `downURL` (`https://members.easynews.com/dl`), `dlFarm` (`auto`), `dlPort`
(observed as the number `443`, but accept a string too), `data` (array of rows),
`fields` (map from column number to label), `stemmed: "true"`.

### Per-row fields

Read **named** fields, not the numeric `"0"`…`"20"` columns.

| Field | Notes |
|---|---|
| `hash` | File id; used in the download URL. |
| `fn`, `extension` | Filename without extension; extension including the dot. **Match on `fn`, not `subject`.** Subjects are often obfuscated or contain other text. |
| `rawSize` | Bytes (integer). It matches the download's `Content-Range` total exactly. |
| `runtime` | Seconds (integer). |
| `xres`, `yres` | Pixels. **Infer resolution from `xres`.** `yres` is cropped by the aspect ratio, so 2160p scope shows `3840×1606` and 1080p scope shows `1920×802`. |
| `vcodec`, `acodec` | e.g. `HEVC`, `H264`, `XVID`, `AV1`; `AC3`, `EAC3`. |
| `alangs`, `slangs` | ISO 639-2 arrays (`eng`, `fre`, `ita`, `pol`; once `fr`) or `null`. Set on about 90% of modern rows. When null, fall back to name heuristics. |
| `audio_tracks`, `subtitle_tracks` | Arrays of arrays; present on about 85% of rows. |
| `passwd`, `virus` | Booleans. Drop the row if either is true. |
| `setid` | **One value per posted file**, not per release, so it is useless for grouping sister episodes. Values ending in `.par2` mark files posted as part of a par2 set. |
| `poster`, `groups`, `ts` | Uploader, newsgroups, post time (unix). |
| `sig` | **Secret.** A per-file download signature. |
| `type` | `VIDEO`, `AUDIO`, … |

## Download

```
GET {downURL}/{dlFarm}/{dlPort}/{hash}{extension}/{urlencode(fn)}{extension}?sig={sig}
Authorization: Basic <user:pass>
```

- **Redirect:** observed 302 to a farm host (`iad-dl-NN.easynews.com`) with its own
  `?sig=`. The farm URL **works without auth**, so it is a bearer URL: never log it.
  Do not forward Basic auth across hosts.
- **Range:** returns `206` with `Content-Range: bytes 0-0/<total>`, so resume and
  segmenting work. `Accept-Ranges` is not sent, so do not depend on it.
- **Stale sig:** a sig goes stale after some hours (per leancode). On 401 or 403, search
  again once for a fresh sig.

## Findings that shape the client

1. **Stemmed matching produces junk.** `severance s02` returns *Airwolf "Severance Pay"*,
   *Law & Order S02E13 "Severance"*, "Severely Weatherbeaten" and more; `the bear`
   returns *B.J. and the Bear*, *The Yogi Bear Show* and *The Island with Bear Grylls*.
   Post-filter strictly: the canonical title must match at the start of `fn`, with
   `[ ._-]` separators, an optional year, then `SxxEyy`.
2. **Samples are everywhere,** about 70% of the Dune results. Drop rows where `fn`
   contains `sample` or runtime is under 10 minutes, unless the request asks for samples.
3. **Season queries work for some shows and not others.** `babylon 5 s05` found all 22
   episodes in 3 pages. `the expanse s02` found all 13. `the bear s02` found 0 in 750
   rows, because "bear" titles crowded them out. `severance s02` found 6. Per-episode
   queries (`the bear s02e01`) are reliable: they return 24–62 single-file releases per
   episode for Babylon 5, The Expanse and The Bear.
4. **Sister releases exist.** Across E01–E05, 23 (Babylon 5), 35 (The Expanse) and
   42 (The Bear) release keys covered all five episodes. Some names carry no tags
   (`BABYLON5 S03E01`, `The.Expanse.S02E01.Safe`), so the key needs a fallback.
5. **Some releases exist only as RAR sets.** For Severance S02 there were about 48 RAR
   rows (`.rar`, `.r00`…`.rNN`, found with `fty[]=ARCHIVE`) against about 8 single
   files. The English 2160p E01 existed only as RARs. In an archive row, `fn` is the
   release name plus the volume suffix.
6. **Foreign dubs are common** among "complete" releases (POLISH, FRENCH, iTALiAN,
   MULTI). `alangs` separates dubs with English as a second track from dubs with no
   English.
7. **Recent high-profile shows are sparse** (Severance S02: one non-sample E04 file).
   Expect gaps and report them; never pretend.

### Probe of 2026-12-09: Transformers: Revenge of the Fallen

Scrubbed captures are in
[`hard-to-find/fixtures/`](hard-to-find/fixtures/): `movie-transformers-rotf.json`,
`movie-transformers-2.json`, `archive-transformers-2-2009-p{1,2,3}.json` and
`hash-111481f1-{video,archive}.json`.

8. **Popular films can have no good single file.** The video search for
   `transformers revenge of the fallen` (55 results) has nothing better than a 1.6 GB
   576p MPEG2. The rest are 700 MB XviD and iPod rips.
9. **The good copies are in RAR sets, and a shorter title finds them.** The archive
   search for `transformers 2 2009` turns up `Transformer2_1080_2009` (174 volumes,
   16.99 GiB, posted as `HD_esp`, so probably Spanish audio; an earlier count of 95
   volumes and 9.96 GB took `.rar` and `.rNN` only and missed the 79 `.sNN` volumes) and `bdr-transformers2`
   (94 volumes, 24.6 GB, a BDREX Blu-ray copy). The full title does not find them; most
   of their volumes are on pages 2 and 3. Neither set is passworded.
10. **Easynews unpacks some RAR sets itself.** A row whose `subject` ends in
    `(<name>.<ext> AutoUnRAR)` is a video file Easynews extracted from a RAR set. It is
    served as an ordinary `VIDEO` row with full metadata (`xres`, `alangs`, `runtime`),
    and the set's volumes are still listed under `ARCHIVE`. Not every set gets this:
    neither set from finding 9 has an AutoUnRAR row. Why some do and others don't is
    *unverified*.

    What the fixtures show (HTF-03): they cannot settle it. The three archive pages
    (`archive-transformers-2-2009-p{1,2,3}.json`) hold 718 volume rows in 86 sets, plus 32 `.zip` and `.cbr` rows (a set is a name
    and poster); an archive search returns no video rows, so no set there can show an
    AutoUnRAR row. The video search `movie-transformers-rotf.json` has 45 AutoUnRAR rows
    among its 55, and none of them names a volume of any of those 86 sets. Only
    `hash-111481f1-*` pairs a set with its AutoUnRAR row (36 volumes, 1 video row), found
    by searching its hash name. So a set can be unpacked without our archive search
    showing it, and nothing here says which sets are. `rank_sets` takes the video rows to
    match against (a subject naming a volume before `AutoUnRAR)`, same set name and poster)
    and drops a matching set as `unpacked by Easynews`; `search --type archive` passes
    none, so it cannot tell, and HTF-07 is where the two searches meet.
11. **Hash names can be searched.** Searching `gps` for an obfuscated 40-hex name
    returns its AutoUnRAR video row (1 result) and its 36 RAR volumes. Hash-named rows
    also turn up in title searches through other fields: `111481f1…932882.mp4` matched
    `transformers 2` through its poster, `AutoBot@transforme.rs`. That file is a 1080p
    English H.264, but it runs 97 minutes against the film's 150. **A hash name says
    nothing about content**, so identity must come from elsewhere (an indexer) and still
    be checked (runtime).

### Probe of 2026-12-11: NZBGeek for the same film

Scrubbed captures are in
[`hard-to-find/fixtures/nzbgeek/`](hard-to-find/fixtures/nzbgeek/): `caps.xml`,
`movie-tt1055369.xml` (`t=movie&imdbid=1055369`, 100 of 131 items),
`movie-tt1055369-extended.xml` (`extended=1`, 5 items) and two NZBs cut to two segments per
file. The API key is replaced by `SCRUBBED-APIKEY` (it appears in every item's `link` and
`enclosure`). Each NZB's `<head>` carried random-looking `password`, `title` and oddly named
`meta` values that look like per-account watermarks; only `name` and `category` are kept.

12. **NZBGeek speaks Newznab at `https://api.nzbgeek.info/api`.** `caps` lists `movie-search`
    with `q,imdbid,genre` and `limits max="100"`. The IMDb id goes without `tt`. A plain item
    has only the `category`, `size` and `guid` attributes; `extended=1` adds `imdb`,
    `imdbtitle`, `imdbyear`, `runtime` (`"149 min"`), `language`, `subs`, `grabs`,
    `password` and `usenetdate`. An NZB is fetched with `t=get&id=<32-hex guid>`; a wrong id
    answers HTTP 200 with `<error code="300" .../>`, so status alone does not mean success.
    `caps` answers without a valid key, so it cannot check one; a search with a bad key
    answers HTTP 200 `<error code="107" description="Account Flagged - Logon To View
    Reason"/>` (`error-bad-key.xml`). A title search (`t=movie&q=transformers revenge of
    the fallen&extended=1`, `movie-q-transformers-revenge-of-the-fallen.xml`) found 112;
    its `password` attribute was `0` on 98 items, `-1` on one and `2` on one (Newznab's
    values are not documented by NZBGeek; *unverified* beyond 0 meaning none).
13. **The indexer knows far more than Easynews shows.** 131 releases of *Revenge of the
    Fallen*, among them 1080p and 2160p WEB-DLs and Blu-ray encodes of 7–30 GB, posted
    between June 2025 and November 2026. Finding 8's Easynews search shows none of them.
14. **NZB file names are mixed.** One NZB (PRoDJi, BluRay 1080p) names its `.mkv` and par2
    files with the release name. The other (PiRaTeS, PCOK WEB-DL 1080p) names its par2 files
    with the release name and its 6.9 GB `.mkv` with a 32-character random name
    (`HBNvLQJ….mkv`). Neither was a RAR set.
15. **Easynews did not have either file.** Searching Easynews for the random `.mkv` name, the
    PRoDJi release name, `transformers PRoDJi` and `transformers revenge fallen 2160p` found
    neither main file; `2160p` found only two `sample.mkv` files of other 2160p releases. Main
    files gone with samples left looks like takedowns. So the indexer can name releases
    Easynews cannot serve, and the hash bridge's yield is *unverified*: `hard-to-find` task 5
    is the checkpoint that decides whether task 6 is built.

## Unknowns

- What `u`, `gx`, `sb` and `spamf` mean, and how `sS=0` differs from `sS=3`. Both
  returned the same data in one probe.
- Whether quoting or other syntax can turn off stemming. Quotes and dots made no
  difference.
- Rate limits. None were seen at 1 request every 1.5 s.
- NZB: `POST /2.0/api/dl-nzb` (from other clients' code, *unverified*). Out of scope.
