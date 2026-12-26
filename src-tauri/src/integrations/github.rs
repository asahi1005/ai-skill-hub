use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
    time::{Duration, Instant},
};

use percent_encoding::percent_decode_str;
use reqwest::{blocking::Client, redirect, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize};
use thiserror::Error;

use crate::{
    domain::skill::MAX_MANIFEST_BYTES,
    security::provenance::matches_blob,
    storage::{
        files::{portable_name, MAX_DEPTH, MAX_ENTRIES, MAX_PACKAGE_BYTES},
        PackageEntry,
    },
};

const API: &str = "https://api.github.com/";
const RAW: &str = "https://raw.githubusercontent.com/";
const PAGE: &str = "https://github.com/";
const TREE_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum GitHubError {
    #[error("provide a public HTTPS GitHub repository, Skill directory, or SKILL.md link")]
    InvalidUrl,
    #[error("GitHub returned HTTP {0} for the requested public resource")]
    Http(StatusCode),
    #[error("GitHub did not return a complete tree or valid object metadata")]
    InvalidResponse,
    #[error("the selected tree does not contain a SKILL.md file")]
    MissingManifest,
    #[error("檔案與 GitHub 來源提交的內容不符：{0}")]
    IntegrityMismatch(String),
    #[error("unsupported GitHub attachment or path: {0}")]
    InvalidAttachment(String),
    #[error("the GitHub response or Skill package exceeds its size limit")]
    TooLarge,
    #[error("the GitHub import timed out")]
    Timeout,
    #[error(transparent)]
    Transport(#[from] reqwest::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, PartialEq, Eq)]
pub struct GitHubSource {
    owner: String,
    repo: String,
    reference: Option<String>,
    directory: Vec<String>,
}

pub struct GitHubPackage {
    pub source_url: String,
    pub commit: String,
    pub directory_name: Option<String>,
    pub entries: Vec<PackageEntry>,
}

impl GitHubSource {
    pub fn parse(text: &str) -> Result<Self, GitHubError> {
        let url = Url::parse(text.trim()).map_err(|_| GitHubError::InvalidUrl)?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            return Err(GitHubError::InvalidUrl);
        }
        let tokens = url
            .path()
            .trim_matches('/')
            .split('/')
            .map(|part| {
                percent_decode_str(part)
                    .decode_utf8()
                    .map(|s| s.into_owned())
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| GitHubError::InvalidUrl)?;
        let [owner, repo, rest @ ..] = tokens.as_slice() else {
            return Err(GitHubError::InvalidUrl);
        };
        if !identifier(owner) || !identifier(repo) {
            return Err(GitHubError::InvalidUrl);
        }

        let (reference, directory) = match (url.host_str(), rest) {
            (Some("github.com"), []) => (None, &rest[..0]),
            (Some("github.com"), [action, reference, directory @ ..]) if action == "tree" => {
                (Some(reference.clone()), directory)
            }
            (Some("github.com"), [action, reference, tail @ ..]) if action == "blob" => {
                (Some(reference.clone()), manifest_parent(tail)?)
            }
            (Some("raw.githubusercontent.com"), [refs, namespace, reference, tail @ ..])
                if refs == "refs" && matches!(namespace.as_str(), "heads" | "tags") =>
            {
                (
                    Some(format!("refs/{namespace}/{reference}")),
                    manifest_parent(tail)?,
                )
            }
            (Some("raw.githubusercontent.com"), [reference, tail @ ..]) => {
                (Some(reference.clone()), manifest_parent(tail)?)
            }
            _ => return Err(GitHubError::InvalidUrl),
        };
        if reference.as_deref().is_some_and(|value| !valid_ref(value))
            || directory.len() > MAX_DEPTH
            || directory
                .iter()
                .any(|part| !portable_name(part) || part.eq_ignore_ascii_case(".git"))
        {
            return Err(GitHubError::InvalidUrl);
        }
        Ok(Self {
            owner: owner.to_ascii_lowercase(),
            repo: repo.to_ascii_lowercase(),
            reference,
            directory: directory.to_vec(),
        })
    }

    fn source_url(&self) -> Url {
        let mut url = endpoint(PAGE, [&*self.owner, &*self.repo]);
        if let Some(reference) = &self.reference {
            url.path_segments_mut()
                .unwrap()
                .push("tree")
                .push(reference)
                .extend(&self.directory);
        }
        url
    }

    fn repository_endpoint<'a>(&'a self, suffix: impl IntoIterator<Item = &'a str>) -> Url {
        endpoint(
            API,
            ["repos", &self.owner, &self.repo].into_iter().chain(suffix),
        )
    }
}

/// Fetches a public package without executing it. Invoke from a blocking worker.
pub fn fetch_public_skill(url: &str) -> Result<GitHubPackage, GitHubError> {
    let source = GitHubSource::parse(url)?;
    let client = Client::builder()
        .user_agent("AI-Skill-Hub")
        .redirect(redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .build()?;
    let start = Instant::now();
    download(&source, |url, limit| {
        let remaining = Duration::from_secs(120)
            .checked_sub(start.elapsed())
            .ok_or(GitHubError::Timeout)?;
        let response = client
            .get(url)
            .timeout(remaining.min(Duration::from_secs(20)))
            .send()?;
        if !response.status().is_success() {
            return Err(GitHubError::Http(response.status()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > limit as u64)
        {
            return Err(GitHubError::TooLarge);
        }
        let mut bytes = Vec::new();
        response.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(GitHubError::TooLarge);
        }
        Ok(bytes)
    })
}

#[derive(Deserialize)]
struct Repository {
    default_branch: String,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
    commit: CommitData,
}

#[derive(Deserialize)]
struct CommitData {
    tree: ObjectId,
}

#[derive(Deserialize)]
struct ObjectId {
    sha: String,
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<TreeEntry>,
    truncated: bool,
}

#[derive(Deserialize)]
struct TreeEntry {
    path: String,
    mode: String,
    #[serde(rename = "type")]
    kind: String,
    sha: String,
    size: Option<usize>,
}

fn download(
    source: &GitHubSource,
    mut get: impl FnMut(Url, usize) -> Result<Vec<u8>, GitHubError>,
) -> Result<GitHubPackage, GitHubError> {
    let reference = match &source.reference {
        Some(reference) => reference.clone(),
        None => {
            read_json::<Repository>(&mut get, source.repository_endpoint([]), TREE_LIMIT)?
                .default_branch
        }
    };
    if !valid_ref(&reference) {
        return Err(GitHubError::InvalidResponse);
    }
    let commit: Commit = read_json(
        &mut get,
        source.repository_endpoint(["commits", &reference]),
        TREE_LIMIT,
    )?;
    let commit_id = object_id(commit.sha)?;
    let mut tree_id = object_id(commit.commit.tree.sha)?;
    for part in &source.directory {
        let tree = read_tree(
            &mut get,
            source.repository_endpoint(["git", "trees", &tree_id]),
        )?;
        let node = tree
            .tree
            .into_iter()
            .find(|node| node.path == *part && node.kind == "tree" && node.mode == "040000")
            .ok_or(GitHubError::MissingManifest)?;
        tree_id = object_id(node.sha)?;
    }
    let mut tree_url = source.repository_endpoint(["git", "trees", &tree_id]);
    tree_url.set_query(Some("recursive=1"));
    let items = read_tree(&mut get, tree_url)?;
    let entries = collect_entries(source, &commit_id, items.tree, &mut get)?;
    Ok(GitHubPackage {
        source_url: source.source_url().into(),
        commit: commit_id,
        directory_name: source.directory.last().cloned(),
        entries,
    })
}

fn collect_entries(
    source: &GitHubSource,
    commit: &str,
    nodes: Vec<TreeEntry>,
    get: &mut impl FnMut(Url, usize) -> Result<Vec<u8>, GitHubError>,
) -> Result<Vec<PackageEntry>, GitHubError> {
    let mut planned = BTreeMap::new();
    let mut folded = BTreeSet::new();
    let mut total = 0usize;
    for node in nodes {
        let parts = node.path.split('/').collect::<Vec<_>>();
        if parts.iter().any(|part| part.eq_ignore_ascii_case(".git")) {
            continue;
        }
        if parts.len() > MAX_DEPTH
            || parts.iter().any(|part| !portable_name(part))
            || !folded.insert(node.path.to_lowercase())
        {
            return Err(GitHubError::InvalidAttachment(node.path));
        }
        if folded.len() > MAX_ENTRIES {
            return Err(GitHubError::TooLarge);
        }

        let blob = match (node.kind.as_str(), node.mode.as_str(), node.size) {
            ("tree", "040000", _) => None,
            ("blob", "100644" | "100755", Some(size)) => {
                total = total.checked_add(size).ok_or(GitHubError::TooLarge)?;
                if total > MAX_PACKAGE_BYTES
                    || (node.path == "SKILL.md" && size > MAX_MANIFEST_BYTES)
                {
                    return Err(GitHubError::TooLarge);
                }
                let object = object_id(node.sha)?;
                if object.len() != commit.len() {
                    return Err(GitHubError::InvalidResponse);
                }
                Some((size, node.mode == "100755", object))
            }
            _ => return Err(GitHubError::InvalidAttachment(node.path)),
        };
        planned.insert(node.path, blob);
    }
    if !matches!(planned.get("SKILL.md"), Some(Some(_))) {
        return Err(GitHubError::MissingManifest);
    }
    for path in planned.keys() {
        if let Some((parent, _)) = path.rsplit_once('/') {
            if !matches!(planned.get(parent), Some(None)) {
                return Err(GitHubError::InvalidAttachment(path.clone()));
            }
        }
    }
    planned
        .into_iter()
        .map(|(path, blob)| {
            let (contents, executable) = if let Some((size, executable, object)) = blob {
                let url = endpoint(
                    RAW,
                    [&*source.owner, &*source.repo, commit]
                        .into_iter()
                        .chain(source.directory.iter().map(String::as_str))
                        .chain(path.split('/')),
                );
                let bytes = get(url, size)?;
                if bytes.len() != size {
                    return Err(GitHubError::InvalidResponse);
                }
                if !matches_blob(&object, &bytes) {
                    return Err(GitHubError::IntegrityMismatch(path));
                }
                (Some(bytes), executable)
            } else {
                (None, false)
            };
            Ok(PackageEntry {
                relative_path: path,
                contents,
                executable,
            })
        })
        .collect()
}

fn read_tree(
    get: &mut impl FnMut(Url, usize) -> Result<Vec<u8>, GitHubError>,
    url: Url,
) -> Result<Tree, GitHubError> {
    let tree: Tree = read_json(get, url, TREE_LIMIT)?;
    if tree.truncated {
        return Err(GitHubError::InvalidResponse);
    }
    Ok(tree)
}

fn read_json<T: DeserializeOwned>(
    get: &mut impl FnMut(Url, usize) -> Result<Vec<u8>, GitHubError>,
    url: Url,
    limit: usize,
) -> Result<T, GitHubError> {
    serde_json::from_slice(&get(url, limit)?).map_err(|_| GitHubError::InvalidResponse)
}

fn endpoint<'a>(base: &str, path: impl IntoIterator<Item = &'a str>) -> Url {
    let mut url = Url::parse(base).expect("fixed GitHub HTTPS origin");
    url.path_segments_mut().unwrap().pop_if_empty().extend(path);
    url
}

fn manifest_parent(parts: &[String]) -> Result<&[String], GitHubError> {
    let (file, parent) = parts.split_last().ok_or(GitHubError::InvalidUrl)?;
    if file != "SKILL.md" {
        return Err(GitHubError::InvalidUrl);
    }
    Ok(parent)
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn valid_ref(value: &str) -> bool {
    value.len() <= 1024
        && value.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control() || "\\~^:?*[".contains(c))
        })
}

fn object_id(value: String) -> Result<String, GitHubError> {
    if matches!(value.len(), 40 | 64) && value.bytes().all(|c| c.is_ascii_hexdigit()) {
        Ok(value.to_ascii_lowercase())
    } else {
        Err(GitHubError::InvalidResponse)
    }
}

#[cfg(test)]
mod tests;
