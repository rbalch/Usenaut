-- Schema version 1 (`PRAGMA user_version = 1`). Nothing here can hold a sig, a download URL
-- or a credential: those never reach this crate's record types.

-- One row per finished pick: what was shown, what was picked, and how.
CREATE TABLE choices (
    id              INTEGER PRIMARY KEY,
    at              TEXT    NOT NULL,   -- 'YYYY-MM-DD HH:MM', UTC
    request         TEXT    NOT NULL,   -- the text the user asked for
    shown           TEXT    NOT NULL,   -- JSON: [{"name": ..., "score": ...}] across every page shown
    picked_rank     INTEGER NOT NULL,   -- 0-based, absolute (page offset + index on the page)
    overrode        INTEGER NOT NULL,   -- 1 when the pick was not Usenaut's own #1
    top_name        TEXT    NOT NULL,   -- Usenaut's own #1
    top_score       INTEGER NOT NULL,
    margin          INTEGER,            -- #1's score minus #2's; NULL with a single candidate
    clear_winner    INTEGER NOT NULL,
    on_clear_winner TEXT    NOT NULL,   -- 'ask' | 'auto'
    authorisation   TEXT    NOT NULL,   -- 'asked' | 'pre_authorised'
    picked_by       TEXT    NOT NULL    -- 'typed' | 'pick_flag' | 'enter_on_preselected' | 'auto'
);

-- One row per file put on disk.
CREATE TABLE downloads (
    id         INTEGER PRIMARY KEY,
    at         TEXT    NOT NULL,        -- 'YYYY-MM-DD HH:MM', UTC
    kind       TEXT    NOT NULL,        -- 'movie' | 'tv'
    title      TEXT    NOT NULL,
    title_key  TEXT    NOT NULL,        -- the title, lower-cased: kept for existing rows, no longer read
    year       INTEGER,
    season     INTEGER,
    episode    INTEGER,
    path       TEXT    NOT NULL,        -- where the file was saved
    size       INTEGER NOT NULL,        -- bytes
    release    TEXT    NOT NULL,        -- the full file name, extension included
    grp        TEXT,                    -- the parsed release group
    score      INTEGER NOT NULL,
    breakdown  TEXT    NOT NULL,        -- JSON: the score's parts, then the total line
    choice_id  INTEGER REFERENCES choices (id)
);

CREATE INDEX downloads_by_title ON downloads (kind, title_key, year);
CREATE INDEX downloads_by_path ON downloads (path);
