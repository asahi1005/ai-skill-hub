CREATE TABLE skills (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    description TEXT NOT NULL CHECK (length(trim(description)) > 0),
    compatibility TEXT,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('local', 'github')),
    source_location TEXT NOT NULL CHECK (length(trim(source_location)) > 0),
    UNIQUE (source_kind, source_location)
);

CREATE TABLE deployments (
    skill_id INTEGER NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    platform TEXT NOT NULL CHECK (length(trim(platform)) > 0),
    location TEXT NOT NULL CHECK (length(trim(location)) > 0),
    state TEXT NOT NULL CHECK (state IN ('enabled', 'disabled')),
    PRIMARY KEY (platform, location)
);

CREATE INDEX deployments_by_skill ON deployments(skill_id);

CREATE TABLE settings (
    key TEXT PRIMARY KEY NOT NULL CHECK (length(trim(key)) > 0),
    value TEXT NOT NULL
);
