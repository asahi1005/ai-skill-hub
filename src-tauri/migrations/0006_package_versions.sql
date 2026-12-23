CREATE TABLE skill_package_versions (
    id INTEGER PRIMARY KEY,
    skill_id INTEGER NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    compatibility TEXT,
    commit_sha TEXT CHECK (length(commit_sha) IN (40, 64) AND commit_sha NOT GLOB '*[^0-9a-f]*'),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE INDEX skill_package_versions_by_skill ON skill_package_versions (skill_id, id DESC);

CREATE TABLE skill_version_entries (
    version_id INTEGER NOT NULL REFERENCES skill_package_versions(id) ON DELETE CASCADE,
    relative_path TEXT NOT NULL CHECK (length(relative_path) > 0),
    contents BLOB,
    executable INTEGER NOT NULL CHECK (executable IN (0, 1)),
    CHECK (contents IS NOT NULL OR executable = 0),
    PRIMARY KEY (version_id, relative_path)
);

ALTER TABLE skills ADD COLUMN active_version_id INTEGER REFERENCES skill_package_versions(id) ON DELETE SET NULL;

INSERT INTO skill_package_versions (skill_id, name, description, compatibility, commit_sha)
SELECT skills.id, name, description, compatibility, commit_sha
FROM skills LEFT JOIN skill_package_github_origins ON skills.id = skill_package_github_origins.skill_id
WHERE EXISTS (SELECT 1 FROM skill_package_entries
    WHERE skill_id = skills.id AND relative_path = 'SKILL.md' AND contents IS NOT NULL);

INSERT INTO skill_version_entries (version_id, relative_path, contents, executable)
SELECT skill_package_versions.id, relative_path, contents, executable
FROM skill_package_entries JOIN skill_package_versions USING (skill_id);

UPDATE skills SET active_version_id = (SELECT id FROM skill_package_versions WHERE skill_id = skills.id);
