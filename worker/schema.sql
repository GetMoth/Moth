CREATE TABLE IF NOT EXISTS reports (
  id TEXT PRIMARY KEY,
  fingerprint TEXT NOT NULL,
  kind TEXT NOT NULL,
  app_version TEXT NOT NULL,
  os TEXT NOT NULL,
  step TEXT NOT NULL,
  schema_version INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  size INTEGER NOT NULL,
  r2_key TEXT,
  issue_number INTEGER
);
CREATE INDEX IF NOT EXISTS reports_created ON reports (created_at);
CREATE INDEX IF NOT EXISTS reports_fp ON reports (fingerprint);

CREATE TABLE IF NOT EXISTS issues (
  fingerprint TEXT PRIMARY KEY,
  issue_number INTEGER,
  count INTEGER NOT NULL DEFAULT 1,
  first_seen INTEGER NOT NULL,
  last_seen INTEGER NOT NULL,
  last_comment_at INTEGER NOT NULL DEFAULT 0,
  reported_at_last_comment INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS rate (
  key TEXT PRIMARY KEY,
  window INTEGER NOT NULL,
  count INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS igdb_cache (
  key TEXT PRIMARY KEY,
  answer TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS igdb_token (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  token TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS active_daily (
  day TEXT NOT NULL,
  platform TEXT NOT NULL,
  version TEXT NOT NULL,
  checks INTEGER NOT NULL DEFAULT 0,
  day_first INTEGER NOT NULL DEFAULT 0,
  week_first INTEGER NOT NULL DEFAULT 0,
  month_first INTEGER NOT NULL DEFAULT 0,
  new_installs INTEGER NOT NULL DEFAULT 0,
  people_share REAL NOT NULL DEFAULT 0,
  PRIMARY KEY (day, platform, version)
);
