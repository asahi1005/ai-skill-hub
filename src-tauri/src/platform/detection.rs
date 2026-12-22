use std::{
    fs,
    path::{Path, PathBuf},
};

use super::Platform;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedPlatform {
    pub platform: Platform,
    pub executable: PathBuf,
}

pub fn detect_on_path(paths: &[PathBuf]) -> Vec<DetectedPlatform> {
    #[cfg(windows)]
    const EXTENSIONS: &[&str] = &[".exe", ".cmd", ".bat"];
    #[cfg(not(windows))]
    const EXTENSIONS: &[&str] = &[""];

    [
        (Platform::Codex, "codex"),
        (Platform::ClaudeCode, "claude"),
        (Platform::GeminiCli, "gemini"),
    ]
    .into_iter()
    .filter_map(|(platform, command)| {
        let executable = paths
            .iter()
            .filter(|dir| dir.is_absolute())
            .flat_map(|dir| {
                EXTENSIONS
                    .iter()
                    .map(move |extension| dir.join(format!("{command}{extension}")))
            })
            .find(|file| is_executable(file))?;
        Some(DetectedPlatform {
            platform,
            executable,
        })
    })
    .collect()
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}
