CREATE TABLE comic_episode (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE,
  branch_id TEXT NOT NULL REFERENCES branch(id),
  title TEXT NOT NULL,
  document TEXT NOT NULL CHECK(json_valid(document)),
  revision INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX idx_comic_episode_project ON comic_episode(project_id, branch_id, created_at);

CREATE TABLE comic_render (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE,
  episode_id TEXT NOT NULL REFERENCES comic_episode(id) ON DELETE CASCADE,
  panel_id TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('queued','running','ready','failed','cancelled','interrupted')),
  input_hash TEXT NOT NULL,
  prompt TEXT NOT NULL,
  model TEXT NOT NULL,
  asset_path TEXT,
  asset_hash TEXT,
  pixel_width INTEGER,
  pixel_height INTEGER,
  candidate_id TEXT REFERENCES candidate(id),
  error TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  finished_at TEXT
);
CREATE INDEX idx_comic_render_episode ON comic_render(episode_id, panel_id, created_at);
CREATE UNIQUE INDEX idx_comic_render_active ON comic_render(episode_id, panel_id) WHERE status IN ('queued','running');
UPDATE project SET schema_version = 12;
