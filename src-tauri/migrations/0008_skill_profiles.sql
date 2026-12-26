CREATE TABLE skill_profiles (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(trim(name)) BETWEEN 1 AND 64),
    revision INTEGER NOT NULL CHECK (revision > 0),
    selection TEXT NOT NULL
);
