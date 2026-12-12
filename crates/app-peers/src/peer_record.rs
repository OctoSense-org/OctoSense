//! What the host keeps to resume an app's peer (ADR 0004 §11): its host
//! token (UPCR-2026-034, the kernel's credential for the peer it created)
//! and the workspace it was created with (octos resumes a peer only under
//! that one), in ONE record per memory namespace, written at once:
//!
//! ```text
//! <state dir>/                      mode 0700
//!     <namespace, '/' → '_'>.peer   mode 0600: {"token", "cwd", "namespace", "name"}
//! ```
//!
//! Brokers before this kept `<ns>.token` and `<ns>.cwd` side by side (the
//! second written separately, and sometimes not at all); [`load`] still
//! reads them, and the next [`save`] replaces them with the record.
//!
//! The state dir also holds the workspace the host makes for a peer whose
//! app has no folder for its agent ([`workspace_path`]):
//!
//! ```text
//! <state dir>/workspaces/           mode 0700
//!     <namespace, '/' → '_'>/       mode 0700: one peer's workspace
//! ```

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerRecord {
    pub token: String,
    /// The workspace the peer was created with; `None`: not known (a peer
    /// from before the record whose `.cwd` was never written).
    pub cwd: Option<String>,
    /// The kernel memory namespace the peer was made under, when it is not
    /// the one the record is kept under (a peer made before accounts were
    /// normalized); `None` in records from before this field: the key.
    pub namespace: Option<String>,
    /// The name a resume finds the peer by; `None` in records from before
    /// this field: the app label and 32 bits of the namespace's tag.
    pub name: Option<String>,
    /// Read from the legacy `.token`/`.cwd` files: save it to migrate.
    pub legacy: bool,
}

fn stem(namespace: &str) -> String {
    namespace.replace('/', "_")
}

fn record_path(dir: &Path, namespace: &str) -> PathBuf {
    dir.join(format!("{}.peer", stem(namespace)))
}

fn legacy_paths(dir: &Path, namespace: &str) -> (PathBuf, PathBuf) {
    let stem = stem(namespace);
    (dir.join(format!("{stem}.token")), dir.join(format!("{stem}.cwd")))
}

fn non_empty(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// The record of `namespace` under `dir`: the record file, else the legacy
/// files.
pub fn load(dir: &Path, namespace: &str) -> Option<PeerRecord> {
    if let Ok(text) = std::fs::read_to_string(record_path(dir, namespace)) {
        let value: Value = serde_json::from_str(&text).ok()?;
        let token = non_empty(value["token"].as_str().map(str::to_owned))?;
        let text = |field: &str| non_empty(value[field].as_str().map(str::to_owned));
        return Some(PeerRecord { token, cwd: text("cwd"), namespace: text("namespace"), name: text("name"), legacy: false });
    }
    let (token, cwd) = legacy_paths(dir, namespace);
    let token = non_empty(std::fs::read_to_string(token).ok())?;
    let cwd = non_empty(std::fs::read_to_string(cwd).ok());
    Some(PeerRecord { token, cwd, namespace: None, name: None, legacy: true })
}

/// Write the record atomically (a temporary file, owner-only, renamed over
/// the old one) in an owner-only directory, then drop the legacy files.
pub fn save(dir: &Path, namespace: &str, record: &PeerRecord) -> Result<(), String> {
    private_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = record_path(dir, namespace);
    let tmp = path.with_extension("peer.tmp");
    let body = json!({ "token": record.token, "cwd": record.cwd, "namespace": record.namespace, "name": record.name }).to_string();
    let write = || -> std::io::Result<()> {
        let _ = std::fs::remove_file(&tmp);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        std::io::Write::write_all(&mut file, body.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, &path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })?;
    let (token, cwd) = legacy_paths(dir, namespace);
    let _ = std::fs::remove_file(token);
    let _ = std::fs::remove_file(cwd);
    Ok(())
}

/// `dir` (and its parents) created, and `dir` itself owner-only.
pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Forget `namespace`'s record and legacy files (moved under another key).
pub fn remove(dir: &Path, namespace: &str) {
    let (token, cwd) = legacy_paths(dir, namespace);
    for path in [record_path(dir, namespace), token, cwd] {
        let _ = std::fs::remove_file(path);
    }
}

/// The folder under a state dir that holds the workspaces the host makes.
const WORKSPACES_DIR: &str = "workspaces";

/// The workspace the host makes for `namespace`'s peer when the app has no
/// folder for its agent: one folder per (app, account), beside the records
/// and so outside the kernel's own state, where octos opens no session
/// (`chat_workspace_reserved`, octos#3392).
pub fn workspace_path(dir: &Path, namespace: &str) -> PathBuf {
    dir.join(WORKSPACES_DIR).join(stem(namespace))
}

/// [`workspace_path`], created owner-only like the state dir above it.
pub fn make_workspace(dir: &Path, namespace: &str) -> std::io::Result<PathBuf> {
    private_dir(dir)?;
    private_dir(&dir.join(WORKSPACES_DIR))?;
    let path = workspace_path(dir, namespace);
    private_dir(&path)?;
    Ok(path)
}

/// Whether `path` is [`workspace_path`] of `namespace`. A record keeps the
/// path as octos resolved it, while the state dir may be named through an
/// alias (`/tmp` on macOS), so the resolved form counts too. The workspace
/// itself may be gone: only the folder above it is resolved.
pub fn is_workspace(dir: &Path, namespace: &str, path: &Path) -> bool {
    let named = workspace_path(dir, namespace);
    let resolved = std::fs::canonicalize(dir.join(WORKSPACES_DIR)).map(|root| root.join(stem(namespace)));
    path == named || resolved.is_ok_and(|resolved| path == resolved)
}

/// Delete the workspace the host made for `namespace`'s peer, with all the
/// agent left in it (octos keeps a workspace the host supplied when it
/// purges the peer). Nothing to delete is not an error.
pub fn remove_workspace(dir: &Path, namespace: &str) -> std::io::Result<()> {
    match std::fs::remove_dir_all(workspace_path(dir, namespace)) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// The namespaces with a record (or legacy token) under `dir` whose
/// namespace starts with `prefix` (for example `app/<app id>/acct-`, every
/// account of one app).
pub fn namespaces_under(dir: &Path, prefix: &str) -> Vec<String> {
    let stem_prefix = stem(prefix);
    let mut found: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix(&stem_prefix)?;
            let rest = rest.strip_suffix(".peer").or_else(|| rest.strip_suffix(".token"))?;
            // A tag is 16 lowercase hex digits (`broker::account_tag`).
            (rest.len() == 16 && rest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| format!("{prefix}{rest}"))
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaces_under_lists_only_well_formed_tags_of_the_app() {
        let dir = std::env::temp_dir().join(format!("peer-record-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["app_rinx_acct-0123456789abcdef.peer", "app_rinx_acct-fedcba9876543210.token", "app_rinx_acct-xyz.peer",
                     "app_rinx_acct-0123456789ABCDEF.peer", "app_rinx_acct-0123.peer", "app_other_acct-0123456789abcdef.peer"] {
            std::fs::write(dir.join(name), "{}").unwrap();
        }
        assert_eq!(namespaces_under(&dir, "app/rinx/acct-"), ["app/rinx/acct-0123456789abcdef", "app/rinx/acct-fedcba9876543210"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    const ALICE: &str = "app/rinx/acct-0123456789abcdef";
    const BOB: &str = "app/rinx/acct-fedcba9876543210";

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("peer-record-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_made_workspace_is_one_owner_only_folder_per_namespace_beside_the_records() {
        let dir = scratch("made");
        let made = make_workspace(&dir, ALICE).unwrap();
        assert_eq!(made, dir.join("workspaces/app_rinx_acct-0123456789abcdef"));
        assert_eq!(made, workspace_path(&dir, ALICE));
        assert!(made.is_dir());
        #[cfg(unix)]
        assert_eq!([mode(&dir), mode(&dir.join("workspaces")), mode(&made)], [0o700; 3]);
        // Another account's is a sibling: neither holds the other.
        let other = make_workspace(&dir, BOB).unwrap();
        assert!(other != made && !other.starts_with(&made) && !made.starts_with(&other));
        // Making it again (a resume) keeps what the agent left in it.
        std::fs::write(made.join("notes.txt"), "kept").unwrap();
        assert_eq!(make_workspace(&dir, ALICE).unwrap(), made);
        assert_eq!(std::fs::read_to_string(made.join("notes.txt")).unwrap(), "kept");
        // The records beside it are still found: a folder is not a record.
        save(&dir, ALICE, &PeerRecord { token: "t".into(), ..PeerRecord::default() }).unwrap();
        assert_eq!(namespaces_under(&dir, "app/rinx/acct-"), [ALICE]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn is_workspace_takes_the_named_and_the_resolved_path_of_that_namespace_only() {
        // The state dir named through an alias, as `/tmp` is on macOS.
        let real = scratch("resolved");
        std::fs::create_dir_all(&real).unwrap();
        let alias = scratch("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        let named = make_workspace(&alias, ALICE).unwrap();
        let resolved = std::fs::canonicalize(&named).unwrap();
        assert_ne!(named, resolved);
        assert!(is_workspace(&alias, ALICE, &named) && is_workspace(&alias, ALICE, &resolved));
        // A removed workspace is still this namespace's: a resume makes it again.
        remove_workspace(&alias, ALICE).unwrap();
        assert!(!named.exists() && is_workspace(&alias, ALICE, &resolved));
        // Never another namespace's folder, nor one above or below.
        assert!(!is_workspace(&alias, BOB, &resolved));
        assert!(!is_workspace(&alias, ALICE, &resolved.join("contexts")));
        assert!(!is_workspace(&alias, ALICE, resolved.parent().unwrap()));
        assert!(!is_workspace(&alias, ALICE, &real));
        let _ = std::fs::remove_file(&alias);
        let _ = std::fs::remove_dir_all(real);
    }

    #[test]
    fn remove_workspace_deletes_that_namespaces_folder_only_and_takes_a_missing_one() {
        let dir = scratch("removed");
        let made = make_workspace(&dir, ALICE).unwrap();
        let other = make_workspace(&dir, BOB).unwrap();
        std::fs::create_dir_all(made.join("contexts/one")).unwrap();
        std::fs::write(made.join("contexts/one/notes.txt"), "the agent's").unwrap();
        save(&dir, ALICE, &PeerRecord { token: "t".into(), ..PeerRecord::default() }).unwrap();
        remove_workspace(&dir, ALICE).unwrap();
        assert!(!made.exists(), "with all that was in it");
        assert!(other.is_dir() && load(&dir, ALICE).is_some(), "nothing else goes");
        remove_workspace(&dir, ALICE).unwrap();
        remove_workspace(&scratch("never-made"), ALICE).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
