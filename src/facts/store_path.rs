//! Where a repository's fact store lives when no `--db` names one
//! (aae-orc-mwws7, the T-store ticket of aae-orc-hypo3; design
//! `docs/design/code-graph-store-and-staleness.md` section 2).
//!
//! kos alone resolves the default path, so a script asks `kos facts where` and
//! never computes a key itself. The store is
//! `<cache>/kos/facts/<host>_<owner>_<repo>-<12 hex of sha256(key)>/facts.db`,
//! with the key taken from the checkout's `origin`, normalized to
//! `host/owner/repo`. A checkout with no usable remote, and a cache directory
//! inside the working tree, are refused with a hint that names `--db`.
//! `--db` always wins and no environment variable sets the store.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;
use sha2::{Digest, Sha256};

use super::cli::refuse;
use crate::error::Result;

/// A resolved default store: the file and the key it was derived from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultStore {
    pub path: PathBuf,
    pub key: String,
}

/// The store to use: `db` when the caller named one, else the default store
/// for the checkout `checkout` names. `checkout` runs only when `db` is absent,
/// so a call that names `--db` never looks at the working directory. A named
/// `--db` is returned untouched, and nothing is created here: a writer calls
/// [`ensure_default_parent`] once its input has been checked.
///
/// # Errors
/// Fails when the default store cannot be resolved, naming `--db` in the hint.
pub fn db_or_default(
    db: Option<PathBuf>,
    checkout: impl FnOnce() -> std::io::Result<PathBuf>,
) -> Result<PathBuf> {
    if let Some(db) = db {
        return Ok(db);
    }
    let checkout = checkout().map_err(|e| {
        refuse(
            format!("cannot read the working directory: {e}"),
            "pass --db to name the store file",
        )
    })?;
    Ok(resolve(&checkout)?.path)
}

/// Make the directory of a default store, with mode 0700 on Unix so the symbols
/// of a private repository are not readable by other users. A path that is not
/// under the default store root (a `--db` the caller named) is left alone, so
/// a named `--db` behaves as before. Call it after the input is validated, so a
/// refused write leaves no directory behind.
///
/// # Errors
/// Fails when the directory cannot be created.
pub(super) fn ensure_default_parent(db: &Path) -> Result<()> {
    let Some(root) = dirs_next::cache_dir().map(|c| c.join("kos").join("facts")) else {
        return Ok(());
    };
    let Some(parent) = db.parent() else {
        return Ok(());
    };
    if !db.starts_with(&root) || parent.exists() {
        return Ok(());
    }
    let mut dirs = fs::DirBuilder::new();
    dirs.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dirs.mode(0o700);
    }
    dirs.create(parent).map_err(|e| {
        refuse(
            format!("cannot create {}: {e}", parent.display()),
            "pass --db to name a store file this kos can write",
        )
    })
}

/// `kos facts where`: print the default store's path and key. Creates nothing.
///
/// # Errors
/// Fails when the default store cannot be resolved.
pub fn where_cmd(checkout: &Path, json: bool) -> Result<()> {
    let store = resolve(checkout)?;
    if json {
        println!(
            "{}",
            json!({"path": store.path.to_string_lossy(), "key": store.key})
        );
    } else {
        println!("path: {}", store.path.display());
        println!("key: {}", store.key);
    }
    Ok(())
}

/// The default store for the checkout at `checkout`.
///
/// # Errors
/// Fails when `checkout` is not a git checkout, has no usable `origin`, the
/// remote does not normalize to `host/owner/repo`, there is no cache
/// directory, or the cache directory is inside the working tree.
pub fn resolve(checkout: &Path) -> Result<DefaultStore> {
    let url = origin_url(checkout)?;
    let key = normalize_remote(&url).map_err(|why| {
        refuse(
            format!(
                "cannot name a store from the remote `{}`: {why}",
                redact_remote(&url)
            ),
            "pass --db to name the store file",
        )
    })?;
    let cache = dirs_next::cache_dir().ok_or_else(|| {
        refuse(
            "this host has no user cache directory",
            "pass --db to name the store file",
        )
    })?;
    let path = cache
        .join("kos")
        .join("facts")
        .join(format!("{}-{}", slug(&key), &digest(&key)[..12]))
        .join("facts.db");
    if let Some(top) = toplevel(checkout)
        && under(&path, &top)
    {
        return Err(refuse(
            format!(
                "the default store {} would be inside the working tree {}",
                path.display(),
                top.display()
            ),
            "pass --db to name a store file outside the working tree",
        ));
    }
    Ok(DefaultStore { path, key })
}

fn git(checkout: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(checkout)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn origin_url(checkout: &Path) -> Result<String> {
    git(checkout, &["config", "--get", "remote.origin.url"]).ok_or_else(|| {
        refuse(
            format!(
                "{} has no `origin` remote, or is not a git checkout, so it has no default store",
                checkout.display()
            ),
            "pass --db to name the store file, or add an origin remote",
        )
    })
}

fn toplevel(checkout: &Path) -> Option<PathBuf> {
    git(checkout, &["rev-parse", "--show-toplevel"])
        .and_then(|t| PathBuf::from(t).canonicalize().ok())
}

/// True when `path`, resolved as far as the file system allows, is under `top`.
fn under(path: &Path, top: &Path) -> bool {
    let mut rest = Vec::new();
    let mut at = path;
    let base = loop {
        if let Ok(real) = at.canonicalize() {
            break real;
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                at = parent;
            }
            _ => break path.to_path_buf(),
        }
    };
    let full = rest.iter().rev().fold(base, |acc, part| acc.join(part));
    full.starts_with(top)
}

/// A remote URL as it may be printed: the userinfo (`user`, `user:token` and
/// the `user@` of the scp form) removed. Every message that names a remote goes
/// through this, since stderr ends up in transcripts and CI logs.
fn redact_remote(url: &str) -> String {
    let (head, rest) = url
        .split_once("://")
        .map_or(("", url), |(scheme, rest)| (scheme, rest));
    let scheme = if head.is_empty() {
        String::new()
    } else {
        format!("{head}://")
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    match rest[..authority_end].rfind('@') {
        Some(at) => format!("{scheme}{}", &rest[at + 1..]),
        None => url.to_string(),
    }
}

/// The scheme's default port, which the key drops.
fn default_port(scheme: &str) -> Option<&'static str> {
    match scheme {
        "https" => Some("443"),
        "http" => Some("80"),
        "ssh" => Some("22"),
        "git" => Some("9418"),
        _ => None,
    }
}

/// Normalize a remote URL to `host/owner/repo`: the scheme, `user@`, a default
/// port, a trailing `/` and `.git` are dropped; the scp form `host:o/r` becomes
/// `host/o/r`; only the host is lowercased. A part that is empty, `.` or `..`
/// is refused, and so is a remote that is a local path.
fn normalize_remote(url: &str) -> std::result::Result<String, String> {
    let url = url.trim();
    let url = url.trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let url = url.trim_end_matches('/');
    let (authority, path) = if let Some((scheme, rest)) = url.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if scheme == "file" {
            return Err("it is a local path".to_string());
        }
        let (authority, path) = rest
            .split_once('/')
            .ok_or_else(|| "it has no owner and repository path".to_string())?;
        let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let authority = match authority.rsplit_once(':') {
            Some((host, port)) if default_port(&scheme) == Some(port) => host,
            _ => authority,
        };
        (authority.to_string(), path.to_string())
    } else {
        let (authority, path) = url
            .split_once(':')
            .filter(|(before, _)| !before.contains('/'))
            .ok_or_else(|| "it is a local path".to_string())?;
        let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        (
            authority.to_string(),
            path.trim_start_matches('/').to_string(),
        )
    };
    if authority.is_empty() || authority.contains(char::is_whitespace) {
        return Err("it names no host".to_string());
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 2 {
        return Err("it has no owner and repository path".to_string());
    }
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return Err("its path has an empty, `.` or `..` part".to_string());
    }
    Ok(format!(
        "{}/{}",
        authority.to_ascii_lowercase(),
        parts.join("/")
    ))
}

/// The key as one path component: every character outside `A-Za-z0-9._-`
/// becomes `_`. Two keys that give one slug are kept apart by the digest.
fn slug(key: &str) -> String {
    key.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn digest(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scp_form_and_a_path_without_a_scheme() {
        assert_eq!(
            normalize_remote("git@github.com:o/r.git").unwrap(),
            "github.com/o/r"
        );
        assert!(normalize_remote("/Users/someone/repo").is_err());
        assert!(normalize_remote("../repo").is_err());
        assert!(normalize_remote("file:///tmp/repo").is_err());
    }

    #[test]
    fn a_printed_remote_has_no_userinfo() {
        for (url, shown) in [
            ("https://u:tok@github.com/o/r", "https://github.com/o/r"),
            ("https://tok@github.com/o/r", "https://github.com/o/r"),
            ("tok@github.com:o/r.git", "github.com:o/r.git"),
            ("u:tok@github.com:o/r.git", "github.com:o/r.git"),
            ("https://github.com/o/r", "https://github.com/o/r"),
            ("/tmp/a@b", "/tmp/a@b"),
        ] {
            assert_eq!(redact_remote(url), shown, "{url}");
        }
    }

    #[test]
    fn the_slug_never_holds_a_separator() {
        assert_eq!(slug("git.example.com:8443/o/r"), "git.example.com_8443_o_r");
    }
}
