CREATE TABLE skill_organization (
    skill_id INTEGER PRIMARY KEY REFERENCES skills(id) ON DELETE CASCADE,
    favorite INTEGER NOT NULL CHECK (favorite IN (0, 1)),
    tags TEXT NOT NULL,
    requirements TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0)
);
