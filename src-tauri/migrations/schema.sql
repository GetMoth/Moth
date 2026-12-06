PRAGMA foreign_keys = ON;

CREATE TABLE profiles (
    uuid            TEXT PRIMARY KEY,
    display_name    TEXT,
    avatar          TEXT,
    tracking_since  TEXT NOT NULL
);

CREATE TABLE linked_accounts (
    uuid            TEXT NOT NULL REFERENCES profiles(uuid),
    platform        TEXT NOT NULL,
    external_id     TEXT NOT NULL,
    PRIMARY KEY (uuid, platform)
);

CREATE TABLE owned_games (
    store_account       TEXT NOT NULL,
    appid                TEXT NOT NULL,
    name                 TEXT NOT NULL,
    playtime_minutes     INTEGER NOT NULL DEFAULT 0,
    installed            INTEGER,
    family_shared        INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (store_account, appid)
);

CREATE TABLE library_snapshots (
    store_account   TEXT NOT NULL,
    at              TEXT NOT NULL,
    total_minutes   INTEGER NOT NULL,
    PRIMARY KEY (store_account, at)
);

CREATE TABLE library_snapshot_games (
    store_account   TEXT NOT NULL,
    at              TEXT NOT NULL,
    appid           TEXT NOT NULL,
    minutes         INTEGER NOT NULL,
    PRIMARY KEY (store_account, at, appid)
);

CREATE TABLE local_games (
    appid   TEXT PRIMARY KEY,
    name    TEXT NOT NULL
);

CREATE TABLE exe_paths (
    appid   TEXT PRIMARY KEY,
    path    TEXT NOT NULL
);

CREATE TABLE game_dirs (
    appid       TEXT PRIMARY KEY,
    directory   TEXT NOT NULL
);

CREATE TABLE hltb_times (
    appid                   TEXT PRIMARY KEY,
    main_hours              REAL,
    main_extra_hours        REAL,
    completionist_hours     REAL,
    needs_review            INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE sessions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    appid       TEXT NOT NULL,
    start       TEXT NOT NULL,
    end         TEXT,
    minutes     REAL,
    source      TEXT,
    flagged     INTEGER NOT NULL DEFAULT 0,
    note        TEXT,
    edited      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_sessions_appid ON sessions(appid);
CREATE INDEX idx_sessions_start ON sessions(start);

CREATE TABLE prefs (
    uuid                  TEXT PRIMARY KEY,
    hours_per_week        REAL NOT NULL DEFAULT 4,
    goal                  TEXT NOT NULL DEFAULT 'main',
    sort_order            TEXT NOT NULL DEFAULT 'started',
    milestones_seen_at    TEXT,
    plan_slots            INTEGER NOT NULL DEFAULT 2,
    tracking_since        TEXT,
    onboarding_done       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE prefs_completed (
    uuid TEXT NOT NULL, appid TEXT NOT NULL, completed_at TEXT NOT NULL,
    PRIMARY KEY (uuid, appid)
);
CREATE TABLE prefs_endless (
    uuid TEXT NOT NULL, appid TEXT NOT NULL,
    PRIMARY KEY (uuid, appid)
);
CREATE TABLE prefs_hidden (
    uuid TEXT NOT NULL, appid TEXT NOT NULL,
    PRIMARY KEY (uuid, appid)
);
CREATE TABLE prefs_wishlist (
    uuid TEXT NOT NULL, appid TEXT NOT NULL,
    PRIMARY KEY (uuid, appid)
);
CREATE TABLE prefs_dismissed_gaps (
    uuid TEXT NOT NULL, gap_key TEXT NOT NULL,
    PRIMARY KEY (uuid, gap_key)
);
CREATE TABLE prefs_manual_times (
    uuid TEXT NOT NULL, appid TEXT NOT NULL, hours REAL NOT NULL,
    PRIMARY KEY (uuid, appid)
);

