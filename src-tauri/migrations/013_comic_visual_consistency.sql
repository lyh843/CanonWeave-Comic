CREATE TABLE comic_visual_profile (
  project_id TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE,
  branch_id TEXT NOT NULL REFERENCES branch(id) ON DELETE CASCADE,
  profile_key TEXT NOT NULL,
  appearance TEXT NOT NULL,
  reference_path TEXT,
  reference_hash TEXT,
  PRIMARY KEY (project_id, branch_id, profile_key)
);

CREATE TABLE comic_reference_mode (
  project_id TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE,
  branch_id TEXT NOT NULL REFERENCES branch(id) ON DELETE CASCADE,
  PRIMARY KEY (project_id, branch_id)
);

CREATE TABLE comic_panel_look (
  episode_id TEXT NOT NULL REFERENCES comic_episode(id) ON DELETE CASCADE,
  panel_id TEXT NOT NULL,
  cast_id TEXT NOT NULL,
  appearance TEXT NOT NULL,
  PRIMARY KEY (episode_id, panel_id, cast_id)
);

CREATE TABLE comic_visual_trial (
  episode_id TEXT NOT NULL REFERENCES comic_episode(id) ON DELETE CASCADE,
  fingerprint TEXT NOT NULL,
  render_id TEXT NOT NULL REFERENCES comic_render(id) ON DELETE CASCADE,
  PRIMARY KEY (episode_id, fingerprint)
);

ALTER TABLE comic_render ADD COLUMN visual_inputs TEXT CHECK(json_valid(visual_inputs));
UPDATE project SET schema_version = 13;
