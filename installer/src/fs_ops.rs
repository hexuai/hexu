#![cfg_attr(not(windows), forbid(unsafe_code))]

use crate::{
    backoff::{BackoffPolicy, RetryState},
    core_services,
};
use hexu_updates_replacement_api::{
    BackupCandidate, BackupSlot, DEFAULT_NUMBERED_SLOT_COUNT, RETRY_DEADLINE_MS, ReplacementEvent,
    ReplacementState, RetryDecision, SlotProbe, StepEffect,
};
use std::{
    env, fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{self, Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

#[allow(dead_code)]
#[path = "paseo_home.rs"]
pub mod paseo_home;

pub const EXE: &str = env::consts::EXE_SUFFIX;

#[derive(Debug, Clone)]
pub struct InstallerError {
    pub kind: &'static str,
    pub message: String,
    pub hint: Option<String>,
}

impl InstallerError {
    pub fn new(kind: &'static str, message: impl ToString) -> Self {
        Self {
            kind,
            message: redact_secrets(&message.to_string()),
            hint: None,
        }
    }

    pub fn hint(mut self, hint: impl ToString) -> Self {
        self.hint = Some(redact_secrets(&hint.to_string()));
        self
    }

    pub fn cancelled() -> Self {
        Self::new("cancelled", "installation cancelled")
    }
}

/// Redaction placeholder substituted when scrubbing credentials or tokens from diagnostics.
pub const REDACTED: &str = "<redacted>";

/// Maximum allowed nesting depth for staged/extracted archive entries.
pub const MAX_EXTRACT_DEPTH: usize = 64;

/// Maximum symlink indirection hops permitted while validating a staged tree.
pub const MAX_SYMLINK_HOPS: usize = 16;

fn is_url_delim(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b')' | b']' | b'}' | b',')
}

fn is_secret_value_delim(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'&' | b';' | b'"' | b'\'' | b',' | b')' | b']' | b'}' | b'<' | b'>'
        )
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=')
}

fn is_word_boundary_before(bytes: &[u8], idx: usize) -> bool {
    idx == 0 || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_')
}

fn starts_with_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.len() >= needle.len() && haystack[..needle.len()].eq_ignore_ascii_case(needle)
}

const URL_SCHEMES: &[&[u8]] = &[
    b"https://",
    b"http://",
    b"socks5h://",
    b"socks5://",
    b"ftp://",
];

const TOKEN_PREFIXES: &[&[u8]] = &[
    b"github_pat_",
    b"ghp_",
    b"gho_",
    b"ghu_",
    b"ghs_",
    b"ghr_",
    b"xoxb-",
    b"xoxp-",
    b"AKIA",
    b"sk-",
];

const AUTH_SCHEMES: &[&[u8]] = &[b"bearer ", b"basic "];

const SECRET_KEYS: &[&[u8]] = &[
    b"proxy-authorization:",
    b"authorization:",
    b"x-api-key:",
    b"set-cookie:",
    b"cookie:",
    b"client_secret=",
    b"refresh_token=",
    b"access_token=",
    b"auth_token=",
    b"password=",
    b"passwd=",
    b"api_key=",
    b"apikey=",
    b"secret=",
    b"token=",
];

fn match_url_prefix(rest: &[u8]) -> Option<usize> {
    URL_SCHEMES
        .iter()
        .find(|scheme| starts_with_ignore_ascii_case(rest, scheme))
        .map(|scheme| scheme.len())
}

fn scan_url_end(bytes: &[u8], start: usize) -> usize {
    let mut end = start;
    while end < bytes.len() && !is_url_delim(bytes[end]) {
        end += 1;
    }
    // Preserve trailing punctuation such as ":" in "{url}: request timed out".
    while end > start && matches!(bytes[end - 1], b':' | b'.' | b';') {
        end -= 1;
    }
    end
}

fn url_needs_redaction(url: &[u8], scheme_len: usize) -> bool {
    let after_scheme = &url[scheme_len..];
    let authority_end = after_scheme
        .iter()
        .position(|&b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    authority.contains(&b'@') || after_scheme.contains(&b'?') || after_scheme.contains(&b'#')
}

/// Zero-allocation detector that reports whether `input` contains URL credentials, query/fragment
/// parameters, auth headers, secret key-value pairs, or known API token prefixes.
pub fn has_secret_pattern(input: &str) -> bool {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if let Some(scheme_len) = match_url_prefix(rest) {
            let end = scan_url_end(bytes, i);
            if url_needs_redaction(&bytes[i..end], scheme_len) {
                return true;
            }
            i = end;
            continue;
        }
        if is_word_boundary_before(bytes, i) {
            for &prefix in TOKEN_PREFIXES {
                if rest.starts_with(prefix) {
                    let after = &rest[prefix.len()..];
                    let tok_len = after.iter().take_while(|&&b| is_token_char(b)).count();
                    if tok_len >= 4 {
                        return true;
                    }
                }
            }
            for &scheme in AUTH_SCHEMES {
                if starts_with_ignore_ascii_case(rest, scheme) {
                    let after = &rest[scheme.len()..];
                    let spaces = after
                        .iter()
                        .take_while(|&&b| b == b' ' || b == b'\t')
                        .count();
                    let val = &after[spaces..];
                    let val_len = val
                        .iter()
                        .take_while(|&&b| !is_secret_value_delim(b))
                        .count();
                    if val_len >= 4 && !val.starts_with(REDACTED.as_bytes()) {
                        return true;
                    }
                }
            }
            for &key in SECRET_KEYS {
                if starts_with_ignore_ascii_case(rest, key) {
                    let after = &rest[key.len()..];
                    let spaces = after
                        .iter()
                        .take_while(|&&b| b == b' ' || b == b'\t')
                        .count();
                    let val = &after[spaces..];
                    if val.starts_with(REDACTED.as_bytes()) {
                        continue;
                    }
                    let val_len = val
                        .iter()
                        .take_while(|&&b| !is_secret_value_delim(b))
                        .count();
                    if val_len > 0 {
                        return true;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// Scrubs userinfo credentials (`user:pass@`), query strings (`?...`), and fragments (`#...`)
/// from a URL string so signed download URLs or proxy credentials never leak into logs or errors.
pub fn sanitize_url_for_error(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let Some(scheme_len) = match_url_prefix(bytes) else {
        return redact_secrets(raw);
    };
    let mut out = String::with_capacity(raw.len());
    out.push_str(&raw[..scheme_len]);
    let after_scheme = &raw[scheme_len..];
    let authority_end = after_scheme
        .bytes()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if let Some(at_pos) = authority.rfind('@') {
        out.push_str(&authority[at_pos + 1..]);
    } else {
        out.push_str(authority);
    }
    let tail = &after_scheme[authority_end..];
    let path_end = tail
        .bytes()
        .position(|b| matches!(b, b'?' | b'#'))
        .unwrap_or(tail.len());
    out.push_str(&tail[..path_end]);
    out
}

/// Redacts embedded URL credentials/query tokens, bearer/basic auth values, known API token
/// prefixes (`ghp_`, `github_pat_`, `sk-`, etc.), and sensitive `key=value` / header values.
pub fn redact_secrets(input: &str) -> String {
    if !has_secret_pattern(input) {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if let Some(scheme_len) = match_url_prefix(rest) {
            let end = scan_url_end(bytes, i);
            if url_needs_redaction(&bytes[i..end], scheme_len) {
                out.push_str(&sanitize_url_for_error(&input[i..end]));
            } else {
                out.push_str(&input[i..end]);
            }
            i = end;
            continue;
        }
        if is_word_boundary_before(bytes, i) {
            let mut matched = false;
            for &prefix in TOKEN_PREFIXES {
                if rest.starts_with(prefix) {
                    let after = &rest[prefix.len()..];
                    let tok_len = after.iter().take_while(|&&b| is_token_char(b)).count();
                    if tok_len >= 4 {
                        out.push_str(REDACTED);
                        i += prefix.len() + tok_len;
                        matched = true;
                        break;
                    }
                }
            }
            if matched {
                continue;
            }
            for &scheme in AUTH_SCHEMES {
                if starts_with_ignore_ascii_case(rest, scheme) {
                    let after = &rest[scheme.len()..];
                    let spaces = after
                        .iter()
                        .take_while(|&&b| b == b' ' || b == b'\t')
                        .count();
                    let val = &after[spaces..];
                    if val.starts_with(REDACTED.as_bytes()) {
                        continue;
                    }
                    let val_len = val
                        .iter()
                        .take_while(|&&b| !is_secret_value_delim(b))
                        .count();
                    if val_len >= 4 {
                        out.push_str(&input[i..i + scheme.len() + spaces]);
                        out.push_str(REDACTED);
                        i += scheme.len() + spaces + val_len;
                        matched = true;
                        break;
                    }
                }
            }
            if matched {
                continue;
            }
            for &key in SECRET_KEYS {
                if starts_with_ignore_ascii_case(rest, key) {
                    let after = &rest[key.len()..];
                    let spaces = after
                        .iter()
                        .take_while(|&&b| b == b' ' || b == b'\t')
                        .count();
                    let val = &after[spaces..];
                    if val.starts_with(REDACTED.as_bytes()) {
                        continue;
                    }
                    let is_header = key.ends_with(b":");
                    let val_len = if is_header {
                        // Header values may be "Bearer <token>" or "Basic <token>".
                        let mut len = val
                            .iter()
                            .take_while(|&&b| !matches!(b, b'\r' | b'\n' | b';' | b','))
                            .count();
                        // Trim trailing whitespace on header value.
                        while len > 0 && val[len - 1].is_ascii_whitespace() {
                            len -= 1;
                        }
                        len
                    } else {
                        val.iter()
                            .take_while(|&&b| !is_secret_value_delim(b))
                            .count()
                    };
                    if val_len > 0 {
                        out.push_str(&input[i..i + key.len() + spaces]);
                        out.push_str(REDACTED);
                        i += key.len() + spaces + val_len;
                        matched = true;
                        break;
                    }
                }
            }
            if matched {
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

impl fmt::Display for InstallerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, "\n{hint}")?;
        }
        Ok(())
    }
}

impl From<io::Error> for InstallerError {
    fn from(err: io::Error) -> Self {
        let base = Self::new("io", err.to_string());
        match err.kind() {
            io::ErrorKind::PermissionDenied => base.hint(
                "close running hexu programs, check that you may write to the install folder, and allow the file if antivirus software blocked it",
            ),
            io::ErrorKind::StorageFull => base.hint("free disk space and try again"),
            _ => base,
        }
    }
}

pub type Result<T = ()> = std::result::Result<T, InstallerError>;

pub fn env_non_empty(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn user_home() -> PathBuf {
    env::home_dir().unwrap_or_default()
}

pub fn resolve_path(path: impl AsRef<Path>) -> PathBuf {
    let mut out = PathBuf::new();
    let base = env::current_dir().unwrap_or_default();
    for part in base.join(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

pub fn default_prefix() -> PathBuf {
    resolve_path(
        env::var_os("HEXU_PREFIX")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home().join(".local")),
    )
}

pub fn default_paseo_home() -> PathBuf {
    let user = user_home();
    let layout = paseo_home::Layout::new(&user);
    match paseo_home::named(&user) {
        Some(dir) => layout.rebase(&dir),
        None => layout.current(),
    }
}

pub fn read_text(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn read_tag(path: impl AsRef<Path>) -> Option<String> {
    read_text(path)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn list_dir(path: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    paths
}

pub fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    fs::set_permissions(_path, fs::Permissions::from_mode(_mode))?;
    Ok(())
}

pub fn mkdir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(path)
}

pub fn sync_dir(_path: &Path) {
    #[cfg(unix)]
    let _ = File::open(_path).and_then(|file| file.sync_all());
}

fn has_unsafe_component_bytes(raw: &[u8], is_first: bool) -> bool {
    if raw.is_empty() || raw == b"." || raw == b".." {
        return true;
    }
    // Reject embedded backslashes, NUL bytes, and ASCII control characters across all platforms.
    if raw
        .iter()
        .any(|&b| b == b'\\' || b == b'/' || b == 0 || b < 0x20 || b == 0x7f)
    {
        return true;
    }
    // Reject Windows drive-letter prefix (e.g. `C:foo`) even when inspected on Unix.
    if is_first && raw.len() >= 2 && raw[0].is_ascii_alphabetic() && raw[1] == b':' {
        return true;
    }
    false
}

/// Zero-allocation validator for archive/extract entry paths.
///
/// Rejects empty paths, `.`-only paths, absolute paths, Windows prefixes/drive-relative paths,
/// parent-directory traversal (`..`), embedded backslashes, NUL/control bytes, and nesting deeper
/// than [`MAX_EXTRACT_DEPTH`].
pub fn is_safe_archive_entry_path(rel: &Path) -> bool {
    let raw = rel.as_os_str().as_encoded_bytes();
    if raw.is_empty()
        || raw
            .iter()
            .any(|&b| b == b'\\' || b == 0 || b < 0x20 || b == 0x7f)
    {
        return false;
    }
    let mut normal_count = 0usize;
    for component in rel.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(seg) => {
                if has_unsafe_component_bytes(seg.as_encoded_bytes(), normal_count == 0) {
                    return false;
                }
                normal_count += 1;
                if normal_count > MAX_EXTRACT_DEPTH {
                    return false;
                }
            }
            Component::Prefix(_) | Component::RootDir | Component::ParentDir => return false,
        }
    }
    normal_count > 0
}

/// Validates an archive/extract entry path and returns a normalized relative [`PathBuf`]
/// containing strictly safe [`Component::Normal`] segments.
pub fn validate_archive_entry_path(rel: &Path) -> Result<PathBuf> {
    if !is_safe_archive_entry_path(rel) {
        return Err(InstallerError::new(
            "path_escape",
            "rejected unsafe archive entry path",
        ));
    }
    let mut out = PathBuf::new();
    for component in rel.components() {
        if let Component::Normal(seg) = component {
            out.push(seg);
        }
    }
    Ok(out)
}

fn lexical_resolve_relative_within(
    canon_root: &Path,
    start_dir: &Path,
    link_target: &Path,
) -> Result<PathBuf> {
    let raw = link_target.as_os_str().as_encoded_bytes();
    if raw.is_empty()
        || raw
            .iter()
            .any(|&b| b == b'\\' || b == 0 || b < 0x20 || b == 0x7f)
    {
        return Err(InstallerError::new(
            "path_escape",
            "rejected unsafe symlink target in staging directory",
        ));
    }
    let mut cur = start_dir.to_path_buf();
    let mut depth = cur
        .strip_prefix(canon_root)
        .map_err(|_| InstallerError::new("path_escape", "symlink base escaped staging root"))?
        .components()
        .count();
    let mut seen_normal = false;
    for component in link_target.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(seg) => {
                if has_unsafe_component_bytes(seg.as_encoded_bytes(), !seen_normal) {
                    return Err(InstallerError::new(
                        "path_escape",
                        "rejected unsafe symlink target component",
                    ));
                }
                seen_normal = true;
                depth += 1;
                if depth > MAX_EXTRACT_DEPTH {
                    return Err(InstallerError::new(
                        "path_escape",
                        "symlink target exceeded maximum staging depth",
                    ));
                }
                cur.push(seg);
            }
            Component::ParentDir => {
                if cur == canon_root || !cur.pop() || !cur.starts_with(canon_root) {
                    return Err(InstallerError::new(
                        "path_escape",
                        "symlink target escapes staging root",
                    ));
                }
                depth = depth.saturating_sub(1);
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(InstallerError::new(
                    "path_escape",
                    "rejected absolute symlink target in staging directory",
                ));
            }
        }
    }
    if !cur.starts_with(canon_root) {
        return Err(InstallerError::new(
            "path_escape",
            "symlink target escapes staging root",
        ));
    }
    Ok(cur)
}

fn resolve_within_canon_root(
    canon_root: &Path,
    rel: &Path,
    allow_missing_leaf: bool,
) -> Result<PathBuf> {
    let normalized = validate_archive_entry_path(rel)?;
    let mut pending: Vec<std::ffi::OsString> = normalized
        .components()
        .rev()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_os_string()),
            _ => None,
        })
        .collect();
    let mut cur = canon_root.to_path_buf();
    let mut hops = 0usize;

    while let Some(seg) = pending.pop() {
        let next = cur.join(&seg);
        match fs::symlink_metadata(&next) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    hops += 1;
                    if hops > MAX_SYMLINK_HOPS {
                        return Err(InstallerError::new(
                            "path_escape",
                            "symlink chain in staging directory exceeded hop limit",
                        ));
                    }
                    let link_target = fs::read_link(&next)?;
                    let resolved = lexical_resolve_relative_within(canon_root, &cur, &link_target)?;
                    let rel_resolved = resolved
                        .strip_prefix(canon_root)
                        .map_err(|_| {
                            InstallerError::new(
                                "path_escape",
                                "symlink resolution escaped staging root",
                            )
                        })?
                        .to_path_buf();
                    cur = canon_root.to_path_buf();
                    for comp in rel_resolved.components().rev() {
                        if let Component::Normal(s) = comp {
                            pending.push(s.to_os_string());
                        }
                    }
                    if pending.len() > MAX_EXTRACT_DEPTH {
                        return Err(InstallerError::new(
                            "path_escape",
                            "symlink expansion exceeded maximum staging depth",
                        ));
                    }
                } else if !pending.is_empty() && !meta.is_dir() {
                    return Err(InstallerError::new(
                        "path_escape",
                        "non-directory component encountered along staged path",
                    ));
                } else {
                    cur = next;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if !allow_missing_leaf {
                    return Err(InstallerError::new(
                        "path_escape",
                        "staged path target does not exist inside staging root",
                    ));
                }
                cur = next;
                while let Some(rest) = pending.pop() {
                    cur.push(rest);
                }
                break;
            }
            Err(err) => return Err(err.into()),
        }
    }

    if !cur.starts_with(canon_root) {
        return Err(InstallerError::new(
            "path_escape",
            "resolved path escaped staging root",
        ));
    }
    if fs::symlink_metadata(&cur).is_ok() {
        let canonical = fs::canonicalize(&cur).map_err(|_| {
            InstallerError::new(
                "path_escape",
                "staged path could not be canonicalized inside staging root",
            )
        })?;
        if !canonical.starts_with(canon_root) {
            return Err(InstallerError::new(
                "path_escape",
                "canonicalized path escaped staging root",
            ));
        }
    }
    Ok(cur)
}

/// Ensures `candidate` (relative or inside `root`) stays strictly within `root` without
/// parent-directory traversal or symlink escapes.
pub fn ensure_within_root(root: &Path, candidate: &Path) -> Result<PathBuf> {
    let root_meta = fs::symlink_metadata(root)?;
    if !root_meta.is_dir() || root_meta.file_type().is_symlink() {
        return Err(InstallerError::new(
            "path_escape",
            "staging root must be a real directory",
        ));
    }
    let canon_root = fs::canonicalize(root)?;
    if candidate.is_absolute() {
        let rel = candidate
            .strip_prefix(&canon_root)
            .or_else(|_| candidate.strip_prefix(root))
            .map_err(|_| {
                InstallerError::new("path_escape", "absolute path is outside staging root")
            })?;
        resolve_within_canon_root(&canon_root, rel, true)
    } else {
        resolve_within_canon_root(&canon_root, candidate, true)
    }
}

fn verify_tree_recursive(canon_root: &Path, dir: &Path, depth: usize) -> Result {
    if depth > MAX_EXTRACT_DEPTH {
        return Err(InstallerError::new(
            "path_escape",
            "staging directory exceeded maximum nesting depth",
        ));
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if !is_safe_archive_entry_path(Path::new(&name)) {
            return Err(InstallerError::new(
                "path_escape",
                "unsafe entry name found in staging directory",
            ));
        }
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            let rel = path.strip_prefix(canon_root).map_err(|_| {
                InstallerError::new("path_escape", "symlink entry outside staging root")
            })?;
            // Reject escaping, absolute, cyclic, or dangling-outside symlinks.
            resolve_within_canon_root(canon_root, rel, false)?;
        } else if kind.is_dir() {
            verify_tree_recursive(canon_root, &path, depth + 1)?;
        } else if !kind.is_file() {
            return Err(InstallerError::new(
                "path_escape",
                "unsupported special file found in staging directory",
            ));
        }
    }
    Ok(())
}

/// Audits an entire staged/extracted directory tree rooted at `root`, rejecting any unsafe entry
/// names, special files, symlink loops, absolute symlinks, or symlinks resolving outside `root`.
pub fn verify_staging_tree(root: &Path) -> Result {
    let root_meta = fs::symlink_metadata(root)?;
    if !root_meta.is_dir() || root_meta.file_type().is_symlink() {
        return Err(InstallerError::new(
            "path_escape",
            "staging root must be a real directory",
        ));
    }
    let canon_root = fs::canonicalize(root)?;
    verify_tree_recursive(&canon_root, &canon_root, 0)
}

fn sync_tree_verified(path: &Path) -> Result {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            sync_tree_verified(&entry.path())?;
        } else if kind.is_file() {
            OpenOptions::new()
                .read(true)
                .write(cfg!(windows))
                .open(entry.path())?
                .sync_all()?;
        }
    }
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    Ok(())
}

pub fn sync_tree(path: &Path) -> Result {
    verify_staging_tree(path)?;
    sync_tree_verified(path)
}

static BACKUP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// RAII atomic staging directory rooted inside the destination's parent directory.
///
/// Guarantees that:
/// - All extracted/written paths are validated against traversal (`..`, absolute paths,
///   backslashes, NUL bytes) and symlink escapes outside the staging root.
/// - Any uncommitted or failed staging attempt automatically removes the entire partial staging
///   directory on drop.
pub struct StagingDir {
    dir: Option<tempfile::TempDir>,
    root: PathBuf,
}

impl StagingDir {
    pub fn new_in(parent: &Path, prefix: &str) -> Result<Self> {
        mkdir(parent)?;
        let dir = tempfile::Builder::new().prefix(prefix).tempdir_in(parent)?;
        set_mode(dir.path(), 0o700)?;
        let root = fs::canonicalize(dir.path())?;
        Ok(Self {
            dir: Some(dir),
            root,
        })
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    pub fn resolve_entry(&self, rel: &Path) -> Result<PathBuf> {
        resolve_within_canon_root(&self.root, rel, true)
    }

    fn create_safe_parent_dirs(&self, normalized_rel: &Path) -> Result<PathBuf> {
        let mut cur = self.root.clone();
        if let Some(parent) = normalized_rel.parent() {
            for comp in parent.components() {
                if let Component::Normal(seg) = comp {
                    cur.push(seg);
                    match fs::symlink_metadata(&cur) {
                        Ok(meta) => {
                            if meta.file_type().is_symlink() || !meta.is_dir() {
                                return Err(InstallerError::new(
                                    "path_escape",
                                    "staging parent path is a symlink or non-directory",
                                ));
                            }
                        }
                        Err(err) if err.kind() == io::ErrorKind::NotFound => {
                            let mut builder = fs::DirBuilder::new();
                            #[cfg(unix)]
                            builder.mode(0o700);
                            builder.create(&cur)?;
                        }
                        Err(err) => return Err(err.into()),
                    }
                }
            }
        }
        Ok(cur)
    }

    /// Safely stages a regular file inside the staging root using `O_CREAT | O_EXCL`
    /// (`create_new`), refusing to follow symlinks or overwrite existing staged entries.
    pub fn write_file(&self, rel: &Path, bytes: &[u8], mode: u32) -> Result<PathBuf> {
        let normalized = validate_archive_entry_path(rel)?;
        let parent_dir = self.create_safe_parent_dirs(&normalized)?;
        let file_name = normalized
            .file_name()
            .ok_or_else(|| InstallerError::new("path_escape", "staged path has no file name"))?;
        let dest = parent_dir.join(file_name);
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(mode & 0o777);
        let mut file = opts.open(&dest)?;
        let write_res = (|| -> io::Result<()> {
            file.write_all(bytes)?;
            file.flush()?;
            set_mode(&dest, mode)?;
            Ok(())
        })();
        if let Err(err) = write_res {
            drop(file);
            let _ = fs::remove_file(&dest);
            return Err(err.into());
        }
        Ok(dest)
    }

    /// Safely extracts a regular file from `reader` with strict byte-limit enforcement.
    pub fn write_file_from_reader(
        &self,
        rel: &Path,
        reader: &mut impl Read,
        max_bytes: u64,
        mode: u32,
    ) -> Result<u64> {
        let normalized = validate_archive_entry_path(rel)?;
        let parent_dir = self.create_safe_parent_dirs(&normalized)?;
        let file_name = normalized
            .file_name()
            .ok_or_else(|| InstallerError::new("path_escape", "staged path has no file name"))?;
        let dest = parent_dir.join(file_name);
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(mode & 0o777);
        let mut file = opts.open(&dest)?;
        let mut buf = [0u8; 16384];
        let mut written = 0u64;
        let copy_res: Result<u64> = (|| {
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                let next = written.saturating_add(n as u64);
                if next > max_bytes {
                    return Err(InstallerError::new(
                        "response_too_large",
                        format!("staged file exceeded maximum size of {max_bytes} bytes"),
                    ));
                }
                file.write_all(&buf[..n])?;
                written = next;
            }
            file.flush()?;
            set_mode(&dest, mode)?;
            Ok(written)
        })();
        if copy_res.is_err() {
            drop(file);
            let _ = fs::remove_file(&dest);
        }
        copy_res
    }

    /// Stages a relative symlink inside the staging directory after proving its target cannot
    /// escape the staging root.
    #[cfg(unix)]
    pub fn stage_symlink(&self, rel: &Path, link_target: &Path) -> Result<PathBuf> {
        let normalized = validate_archive_entry_path(rel)?;
        let parent_dir = self.create_safe_parent_dirs(&normalized)?;
        let _ = lexical_resolve_relative_within(&self.root, &parent_dir, link_target)?;
        let file_name = normalized
            .file_name()
            .ok_or_else(|| InstallerError::new("path_escape", "staged symlink has no file name"))?;
        let dest = parent_dir.join(file_name);
        if fs::symlink_metadata(&dest).is_ok() {
            return Err(InstallerError::new(
                "conflict",
                "staged symlink path already exists",
            ));
        }
        std::os::unix::fs::symlink(link_target, &dest)?;
        if let Err(err) = resolve_within_canon_root(&self.root, &normalized, false) {
            let _ = fs::remove_file(&dest);
            return Err(err);
        }
        Ok(dest)
    }

    pub fn verify_tree(&self) -> Result {
        verify_staging_tree(&self.root)
    }

    /// Atomically replaces `target` with staged regular file `rel`, then removes the staging dir.
    pub fn commit_file(mut self, rel: &Path, target: &Path) -> Result {
        let staged = resolve_within_canon_root(&self.root, rel, false)?;
        replace_executable(&staged, target)?;
        self.cleanup();
        Ok(())
    }

    /// Atomically promotes the entire staged directory into `target` with rollback on failure.
    pub fn commit_dir(self, target: &Path) -> Result {
        let res = self.commit_dir_with(
            target,
            verify_staging_tree,
            sync_tree_verified,
            |from, to| fs::rename(from, to),
            |p| fs::remove_dir_all(p),
        );
        if let Some(parent) = target.parent() {
            sync_dir(parent);
        }
        res
    }

    /// Injectable staging-directory commit & rollback state machine for deterministic fault testing.
    pub fn commit_dir_with<FVerify, FSync, FRename, FRemove>(
        mut self,
        target: &Path,
        mut verify: FVerify,
        mut sync: FSync,
        mut rename: FRename,
        mut remove_dir_all: FRemove,
    ) -> Result
    where
        FVerify: FnMut(&Path) -> Result,
        FSync: FnMut(&Path) -> Result,
        FRename: FnMut(&Path, &Path) -> io::Result<()>,
        FRemove: FnMut(&Path) -> io::Result<()>,
    {
        let parent = target.parent().ok_or_else(|| {
            InstallerError::new(
                "io",
                format!("{} has no parent directory", target.display()),
            )
        })?;
        mkdir(parent)?;
        verify(&self.root)?;
        sync(&self.root)?;

        let target_exists = fs::symlink_metadata(target).is_ok();
        if !target_exists {
            rename(&self.root, target)?;
            self.disarm();
            return Ok(());
        }

        let target_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "target".to_owned());
        let seq = BACKUP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let backup = parent.join(format!(".{target_name}.backup-{}-{seq}", process::id()));

        rename(target, &backup)?;
        match rename(&self.root, target) {
            Ok(()) => {
                self.disarm();
                let _ = remove_dir_all(&backup);
                Ok(())
            }
            Err(install_err) => {
                let rollback = rename(&backup, target);
                self.cleanup();
                match rollback {
                    Ok(()) => Err(install_err.into()),
                    Err(restore_err) => Err(InstallerError::new(
                        "io",
                        format!(
                            "{install_err}; could not restore backup {}: {restore_err}",
                            backup.display()
                        ),
                    )),
                }
            }
        }
    }

    fn disarm(&mut self) {
        if let Some(dir) = self.dir.take() {
            let _ = dir.keep();
        }
    }

    fn cleanup(&mut self) {
        if let Some(dir) = self.dir.take()
            && dir.close().is_err()
            && self.root.exists()
        {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// Removes leftover partial staging directories matching `prefix` inside `parent`, skipping
/// symlinks so an attacker cannot redirect cleanup outside `parent`.
pub fn cleanup_stale_staging_dirs(parent: &Path, prefix: &str) -> Result<usize> {
    if prefix.is_empty() || !parent.exists() {
        return Ok(0);
    }
    let mut removed = 0usize;
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with(prefix) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() && !kind.is_symlink() {
            fs::remove_dir_all(entry.path())?;
            removed += 1;
        }
    }
    if removed > 0 {
        sync_dir(parent);
    }
    Ok(removed)
}

pub fn atomic_write(
    path: &Path,
    permissions: u32,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result {
    let parent = path.parent().unwrap_or(Path::new("."));
    mkdir(parent)?;
    let mut draft = tempfile::NamedTempFile::new_in(parent)?;
    write(draft.as_file_mut())?;
    set_mode(draft.path(), permissions)?;
    draft.as_file().sync_all()?;
    draft.persist(path).map_err(|err| err.error)?;
    sync_dir(parent);
    Ok(())
}

pub fn write_private(path: &Path, data: impl AsRef<[u8]>) -> Result {
    atomic_write(path, 0o600, |file| file.write_all(data.as_ref()))
}

#[cfg(unix)]
pub fn atomic_symlink(target: &Path, link: &Path) -> Result {
    let parent = link.parent().unwrap_or(Path::new("."));
    mkdir(parent)?;
    let dir = tempfile::tempdir_in(parent)?;
    let tmp = dir.path().join("link");
    std::os::unix::fs::symlink(target, &tmp)?;
    fs::rename(tmp, link)?;
    sync_dir(parent);
    Ok(())
}

pub fn link_path(bin_dir: &Path, name: &str) -> PathBuf {
    bin_dir.join(if cfg!(windows) {
        format!("{name}.cmd")
    } else {
        name.to_owned()
    })
}

pub fn create_launcher(target: &Path, link: &Path) -> Result {
    #[cfg(unix)]
    {
        atomic_symlink(target, link)
    }
    #[cfg(windows)]
    {
        write_private(
            link,
            format!("@echo off\r\nREM hexu\r\n\"{}\" %*\r\n", target.display()),
        )
    }
}

pub fn launcher_target(opt_dir: &Path, bin_dir: &Path, name: &str) -> Option<PathBuf> {
    let link = link_path(bin_dir, name);
    link.symlink_metadata().ok()?;
    #[cfg(unix)]
    let target = fs::read_link(&link).ok().filter(|t| {
        if name == "hexu-ui" {
            t.starts_with(opt_dir)
        } else {
            ["paseo", "hexud", "hexu-server"]
                .iter()
                .any(|n| *t == opt_dir.join("current").join(n))
        }
    });
    #[cfg(windows)]
    let target = read_text(&link)
        .and_then(|s| {
            s.strip_prefix("@echo off\r\nREM hexu\r\n\"")?
                .strip_suffix("\" %*\r\n")
                .map(PathBuf::from)
        })
        .filter(|t| {
            t.parent().and_then(Path::parent) == Some(opt_dir)
                && t.file_name().is_some_and(|n| {
                    if name == "hexu-ui" {
                        n == "hexu-ui.exe"
                    } else {
                        n == "hexud.exe" || n == "paseo.exe" || n == "hexu-server.exe"
                    }
                })
        });
    Some(target.unwrap_or_default())
}

pub fn is_foreign_launcher(opt_dir: &Path, bin_dir: &Path, name: &str) -> bool {
    launcher_target(opt_dir, bin_dir, name).is_some_and(|t| t.as_os_str().is_empty())
}

pub fn replace_executable(staged: &Path, target: &Path) -> Result {
    let staged_meta = fs::symlink_metadata(staged)?;
    if staged_meta.file_type().is_symlink() || !staged_meta.is_file() {
        return Err(InstallerError::new(
            "path_escape",
            "staged executable must be a regular file",
        ));
    }
    if let Ok(target_meta) = fs::symlink_metadata(target)
        && target_meta.is_dir()
    {
        return Err(InstallerError::new(
            "io",
            format!("{} is a directory", target.display()),
        ));
    }
    let parent = target.parent().ok_or_else(|| {
        InstallerError::new(
            "io",
            format!("{} has no parent directory", target.display()),
        )
    })?;
    mkdir(parent)?;
    set_mode(staged, 0o755)?;
    OpenOptions::new()
        .read(true)
        .write(cfg!(windows))
        .open(staged)?
        .sync_all()?;
    #[cfg(windows)]
    {
        swap(staged, target)?;
        for old in set_aside(target) {
            let _ = fs::remove_file(old);
        }
    }
    #[cfg(unix)]
    fs::rename(staged, target)?;
    sync_dir(parent);
    Ok(())
}

/// Bounded exponential backoff for waiting on child process exit (`10ms -> 250ms` cap).
pub const COMMAND_WAIT_BACKOFF: BackoffPolicy = BackoffPolicy {
    initial_delay: Duration::from_millis(10),
    max_delay: Duration::from_millis(250),
    max_attempts: None,
    jitter_ratio_bps: 0,
};

/// Bounded exponential backoff cap for retrying scanner-held Windows renames within
/// `updates.replacement` v1's `RETRY_DEADLINE_MS` window (`100ms -> 500ms` cap).
pub const RENAME_RETRY_MAX_DELAY: Duration = Duration::from_millis(500);

/// Returns the filesystem path for backup `slot` beside `target`.
pub fn slot_path(target: &Path, slot: BackupSlot) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let old = match slot {
        BackupSlot::Legacy => format!("{name}.old"),
        BackupSlot::Numbered(n) => format!(".{name}.{n}.old"),
    };
    target.with_file_name(old)
}

/// Yields all recognized backup slots in `updates.replacement` v1 order (`0..10`, then `Legacy`).
pub fn backup_slots() -> impl Iterator<Item = BackupSlot> {
    (0..DEFAULT_NUMBERED_SLOT_COUNT)
        .map(BackupSlot::Numbered)
        .chain(std::iter::once(BackupSlot::Legacy))
}

/// The names of replaced programs, which stay until the last process that runs them ends. Versions up
/// to 1.0.2 used the legacy `{name}.old` slot. `hexu` and `hexu-ui` use and delete the same names.
pub fn set_aside(target: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    backup_slots().map(move |slot| slot_path(target, slot))
}

/// Picks the newest readable backup for `target` through the bound `updates.replacement` v1 service:
/// newest `mtime` wins, breaking equal-`mtime` ties (common on FAT32 2-second timestamps) by ascending
/// numbered slot (`.0.old` .. `.9.old`), with the legacy `{name}.old` slot last.
pub fn select_recovery_backup(target: &Path) -> Option<PathBuf> {
    let mut candidates = [BackupCandidate {
        slot: BackupSlot::Legacy,
        readable: false,
        modified_at: 0,
    }; DEFAULT_NUMBERED_SLOT_COUNT as usize + 1];

    for (slot, entry) in backup_slots().zip(candidates.iter_mut()) {
        let modified = slot_path(target, slot)
            .metadata()
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok());
        *entry = match modified {
            Some(ts) => BackupCandidate {
                slot,
                readable: true,
                modified_at: ts.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()),
            },
            None => BackupCandidate {
                slot,
                readable: false,
                modified_at: 0,
            },
        };
    }

    core_services::updates_replacement()
        .select_recovery_backup(&candidates)
        .map(|slot| slot_path(target, slot))
}

/// Evaluates `updates.replacement` v1 retry eligibility and computes the next bounded backoff delay
/// for a held-file Windows rename error without sleeping past `RETRY_DEADLINE_MS`.
pub fn rename_retry_delay(
    raw_os_error: Option<i32>,
    elapsed: Duration,
    retry_attempt: u32,
) -> Option<Duration> {
    let code = raw_os_error.and_then(|c| u32::try_from(c).ok())?;
    let elapsed_ms = elapsed.as_millis().min(u64::MAX as u128) as u64;
    match core_services::updates_replacement().retry_decision(code, elapsed_ms) {
        RetryDecision::Retry { delay_ms } => {
            let policy = BackoffPolicy {
                initial_delay: Duration::from_millis(delay_ms),
                max_delay: RENAME_RETRY_MAX_DELAY,
                max_attempts: None,
                jitter_ratio_bps: 0,
            };
            let remaining = Duration::from_millis(RETRY_DEADLINE_MS.saturating_sub(elapsed_ms));
            if remaining.is_zero() {
                None
            } else {
                Some(policy.delay_for_attempt(retry_attempt, 0).min(remaining))
            }
        }
        RetryDecision::SurfaceError => None,
    }
}

/// Runs `attempt` with `updates.replacement` v1 retry eligibility and bounded exponential backoff.
pub fn retry_scanned_with<T>(
    mut attempt: impl FnMut() -> io::Result<T>,
    mut sleep_fn: impl FnMut(Duration),
) -> io::Result<T> {
    let start = Instant::now();
    let mut retry_attempt = 0u32;
    loop {
        match attempt() {
            Err(err) => {
                if let Some(delay) =
                    rename_retry_delay(err.raw_os_error(), start.elapsed(), retry_attempt)
                {
                    sleep_fn(delay);
                    retry_attempt = retry_attempt.saturating_add(1);
                } else {
                    return Err(err);
                }
            }
            result => return result,
        }
    }
}

fn rename_scanned(from: &Path, to: &Path) -> io::Result<()> {
    retry_scanned_with(|| fs::rename(from, to), thread::sleep)
}

/// Brings back the latest replaced program if an interrupted update left none at `target`.
pub fn recover_executable(target: &Path) -> io::Result<()> {
    if target.try_exists()? {
        return Ok(());
    }
    match select_recovery_backup(target) {
        Some(old) => rename_scanned(&old, target),
        None => Ok(()),
    }
}

/// Drives the bound `updates.replacement` v1 state machine for replacing `target` with `staged`,
/// using caller-provided filesystem operations so deterministic recovery simulations exercise the
/// exact production transition, slot-allocation, and rollback logic on every platform.
pub fn swap_executable_with<FExists, FReclaim, FHardLink, FRename, FRemove>(
    staged: &Path,
    target: &Path,
    mut target_exists: FExists,
    mut reclaim_slot: FReclaim,
    mut hard_link: FHardLink,
    mut rename: FRename,
    mut remove_file: FRemove,
) -> io::Result<ReplacementState>
where
    FExists: FnMut(&Path) -> io::Result<bool>,
    FReclaim: FnMut(&Path) -> bool,
    FHardLink: FnMut(&Path, &Path) -> io::Result<()>,
    FRename: FnMut(&Path, &Path) -> io::Result<()>,
    FRemove: FnMut(&Path) -> io::Result<()>,
{
    let svc = core_services::updates_replacement();
    let mut state = ReplacementState::Start;
    let mut aside: Option<PathBuf> = None;
    let mut install_err: Option<io::Error> = None;
    let mut restore_err: Option<io::Error> = None;

    loop {
        let event = match svc.effect(state) {
            StepEffect::ProbeTargetAndAllocateSlot => {
                if !target_exists(target)? {
                    ReplacementEvent::TargetAbsent
                } else {
                    let mut probes = [SlotProbe {
                        slot: BackupSlot::Numbered(0),
                        reclaimable: false,
                    }; DEFAULT_NUMBERED_SLOT_COUNT as usize];
                    let mut claimed = false;
                    for (n, probe) in probes.iter_mut().enumerate() {
                        let slot = BackupSlot::Numbered(n as u32);
                        let reclaimable = if claimed {
                            false
                        } else {
                            let ok = reclaim_slot(&slot_path(target, slot));
                            if ok {
                                claimed = true;
                            }
                            ok
                        };
                        *probe = SlotProbe { slot, reclaimable };
                    }
                    let slot = svc.select_backup_slot(&probes).ok_or_else(|| {
                        io::Error::other(format!(
                            "too many old versions of {} still run",
                            target.display()
                        ))
                    })?;
                    aside = Some(slot_path(target, slot));
                    ReplacementEvent::SlotAllocated
                }
            }
            StepEffect::TryHardLink => match hard_link(target, aside.as_ref().unwrap()) {
                Ok(()) => ReplacementEvent::HardLinkOk,
                Err(_) => ReplacementEvent::HardLinkErr,
            },
            StepEffect::RenameTargetToBackup => match rename(target, aside.as_ref().unwrap()) {
                Ok(()) => ReplacementEvent::MoveOriginalOk,
                Err(err) => {
                    install_err = Some(err);
                    ReplacementEvent::MoveOriginalErr
                }
            },
            StepEffect::RenameStagedToTarget => match rename(staged, target) {
                Ok(()) => ReplacementEvent::InstallOk,
                Err(err) => {
                    install_err = Some(err);
                    ReplacementEvent::InstallErr
                }
            },
            StepEffect::RenameBackupToTarget => match rename(aside.as_ref().unwrap(), target) {
                Ok(()) => ReplacementEvent::RestoreOk,
                Err(err) => {
                    restore_err = Some(err);
                    ReplacementEvent::RestoreErr
                }
            },
            StepEffect::RemoveBackupAndFail => {
                let _ = remove_file(aside.as_ref().unwrap());
                return Err(install_err.unwrap());
            }
            StepEffect::FinishOk => return Ok(state),
            StepEffect::FailOriginalIntact | StepEffect::FailRestored => {
                return Err(install_err.unwrap());
            }
            StepEffect::FailBackupRetained => {
                let err = install_err.unwrap();
                let restore = restore_err.unwrap();
                return Err(io::Error::other(format!(
                    "{err}; could not restore {}: {restore}",
                    aside.as_ref().unwrap().display()
                )));
            }
        };
        state = svc.transition(state, event);
    }
}

/// Windows neither overwrites nor deletes the only name of a running program. It does replace one of
/// several names, so the old program gets a second one first and `target` always names a whole program.
/// Driven by the bound `updates.replacement` v1 policy service.
#[cfg(windows)]
fn swap(staged: &Path, target: &Path) -> io::Result<()> {
    recover_executable(target)?;
    swap_executable_with(
        staged,
        target,
        |p| p.try_exists(),
        |old| old.symlink_metadata().is_err() || fs::remove_file(old).is_ok(),
        |src, dst| fs::hard_link(src, dst),
        rename_scanned,
        |p| fs::remove_file(p),
    )?;
    Ok(())
}

pub fn release_bin(dir: &Path) -> Option<PathBuf> {
    ["hexu-server", "hexud", "paseo"]
        .map(|name| dir.join(format!("{name}{EXE}")))
        .into_iter()
        .find(|p| p.is_file())
}

pub fn preserve_existing_paseo(home: &Path) -> bool {
    let plugins = home.join("plugins");
    let managed = [home, &plugins]
        .iter()
        .any(|p| p.join(".hexu-seeded.json").exists())
        || list_dir(&plugins).iter().any(|p| {
            p.symlink_metadata().is_ok_and(|m| m.is_dir())
                && !p.file_name().unwrap().to_string_lossy().starts_with('.')
                && p.join(".hexu-bundled").exists()
        });
    home.exists()
        && !managed
        && [
            "config.json",
            "paseo.db",
            "daemon.sqlite",
            "daemon.pid",
            "paseo.pid",
            "daemon.sock",
            "paseo.sock",
        ]
        .iter()
        .any(|name| home.join(name).symlink_metadata().is_ok())
}

#[cfg(unix)]
fn same_lock_file(file: &File, path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let opened = file.metadata()?;
    let named = path.symlink_metadata()?;
    Ok((opened.dev(), opened.ino()) == (named.dev(), named.ino()))
}

#[cfg(windows)]
fn same_lock_file(file: &File, path: &Path) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let identity = |file: &File| {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    };
    Ok(identity(file)? == identity(&File::open(path)?)?)
}

pub struct PrefixLock(File);

impl PrefixLock {
    pub fn acquire(path: &Path, label: &Path) -> Result<Self> {
        use std::io::Seek as _;
        let parent = path.parent().unwrap_or(Path::new("."));
        mkdir(parent)?;
        let locked = || {
            InstallerError::new(
                "locked",
                format!("another hexu process is updating {}", label.display()),
            )
            .hint("wait for it to finish and try again")
        };
        for _ in 0..5 {
            let mut options = OpenOptions::new();
            options.read(true).write(true).create(true).truncate(false);
            #[cfg(unix)]
            options.mode(0o600);
            let mut file = options.open(path)?;
            match file.try_lock() {
                Ok(()) => {}
                Err(fs::TryLockError::WouldBlock) => return Err(locked()),
                Err(fs::TryLockError::Error(err)) => return Err(err.into()),
            }
            match same_lock_file(&file, path) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err.into()),
            }
            file.rewind()?;
            let record = format!("{}\n\nflock\n", process::id());
            file.write_all(record.as_bytes())?;
            file.set_len(record.len() as u64)?;
            file.sync_all()?;
            sync_dir(parent);
            return Ok(Self(file));
        }
        Err(locked())
    }
}

impl Drop for PrefixLock {
    fn drop(&mut self) {
        let _ = self.0.set_len(0);
        let _ = self.0.sync_all();
        let _ = self.0.unlock();
    }
}

pub fn run_command(command: &mut Command, timeout_secs: u64) -> io::Result<Output> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let drain = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut data = Vec::new();
            let _ = pipe.read_to_end(&mut data);
            data
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut backoff = RetryState::new(COMMAND_WAIT_BACKOFF, 0);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        };
        if remaining.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        let delay = backoff
            .next_delay()
            .unwrap_or(COMMAND_WAIT_BACKOFF.max_delay)
            .min(remaining);
        thread::sleep(delay);
    };
    Ok(Output {
        status,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn write_with_mtime(path: &Path, content: &[u8], mtime: SystemTime) {
        let mut file = File::create(path).unwrap();
        file.write_all(content).unwrap();
        file.set_modified(mtime).unwrap();
    }

    #[test]
    fn recovery_tie_break_prefers_zero_then_ascending_numbered_then_legacy_last() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("hexu.exe");
        let same_time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        let legacy = dir.path().join("hexu.exe.old");
        let slot9 = dir.path().join(".hexu.exe.9.old");
        let slot2 = dir.path().join(".hexu.exe.2.old");
        let slot0 = dir.path().join(".hexu.exe.0.old");

        // Legacy only -> Legacy selected.
        write_with_mtime(&legacy, b"legacy", same_time);
        assert_eq!(select_recovery_backup(&target), Some(legacy.clone()));

        // Equal mtime: .9.old beats Legacy.
        write_with_mtime(&slot9, b"slot9", same_time);
        assert_eq!(select_recovery_backup(&target), Some(slot9.clone()));

        // Equal mtime: .2.old beats .9.old and Legacy.
        write_with_mtime(&slot2, b"slot2", same_time);
        assert_eq!(select_recovery_backup(&target), Some(slot2.clone()));

        // Equal mtime: .0.old beats all other numbered slots and Legacy.
        write_with_mtime(&slot0, b"slot0", same_time);
        assert_eq!(select_recovery_backup(&target), Some(slot0));
    }

    #[test]
    fn recovery_prefers_strictly_newer_mtime_over_lower_slot_number() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("hexu.exe");
        let older = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let newer = UNIX_EPOCH + Duration::from_secs(1_700_000_002);

        let legacy = dir.path().join("hexu.exe.old");
        let slot0 = dir.path().join(".hexu.exe.0.old");
        let slot7 = dir.path().join(".hexu.exe.7.old");

        write_with_mtime(&slot0, b"slot0", older);
        write_with_mtime(&legacy, b"legacy", newer);
        assert_eq!(select_recovery_backup(&target), Some(legacy));

        let newest = UNIX_EPOCH + Duration::from_secs(1_700_000_004);
        write_with_mtime(&slot7, b"slot7", newest);
        assert_eq!(select_recovery_backup(&target), Some(slot7));
    }

    #[test]
    fn recovery_returns_none_when_no_backups_exist() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("hexu.exe");
        assert_eq!(select_recovery_backup(&target), None);
    }
}
