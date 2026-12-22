CREATE TABLE skill_package_github_origins (
    skill_id INTEGER PRIMARY KEY REFERENCES skills(id) ON DELETE CASCADE,
    commit_sha TEXT NOT NULL CHECK (
        length(commit_sha) IN (40, 64) AND commit_sha NOT GLOB '*[^0-9a-f]*'
    )
);
