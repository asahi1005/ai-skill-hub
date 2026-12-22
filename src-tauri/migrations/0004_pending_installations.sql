CREATE TABLE pending_installations (
    location TEXT PRIMARY KEY NOT NULL,
    skill_id INTEGER NOT NULL REFERENCES skills(id) ON DELETE RESTRICT,
    platform TEXT NOT NULL,
    stage_name TEXT NOT NULL,
    directory_id TEXT
);
