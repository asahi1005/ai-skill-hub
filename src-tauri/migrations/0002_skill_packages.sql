CREATE TABLE skill_package_entries (
    skill_id INTEGER NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    relative_path TEXT NOT NULL CHECK (length(relative_path) > 0),
    contents BLOB,
    executable INTEGER NOT NULL CHECK (executable IN (0, 1)),
    CHECK (contents IS NOT NULL OR executable = 0),
    PRIMARY KEY (skill_id, relative_path)
);
