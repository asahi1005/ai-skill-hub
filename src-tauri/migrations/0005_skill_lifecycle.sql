ALTER TABLE deployments ADD COLUMN directory_id TEXT;
ALTER TABLE deployments ADD COLUMN parked_id TEXT;
ALTER TABLE deployments ADD COLUMN restored_from TEXT;

CREATE TABLE skill_backups (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id INTEGER NOT NULL REFERENCES skills(id) ON DELETE RESTRICT,
    platform TEXT NOT NULL,
    location TEXT NOT NULL,
    directory_id TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    from_uninstall INTEGER NOT NULL CHECK (from_uninstall IN (0, 1))
);
CREATE INDEX skill_backups_by_deployment ON skill_backups (location, platform, skill_id);

CREATE TABLE pending_skill_moves (
    location TEXT PRIMARY KEY NOT NULL,
    skill_id INTEGER NOT NULL REFERENCES skills(id) ON DELETE RESTRICT,
    platform TEXT NOT NULL,
    job TEXT NOT NULL
);
