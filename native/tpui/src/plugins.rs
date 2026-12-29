//! Native data models and logic for `paseo-subscriptions`, `paseo-alias`, and `paseo-cleanup`.

#![allow(dead_code)]

use crate::processes::LongRunning;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

/// Plugin entry returned by `plugin.list.response`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginListItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub required: Option<bool>,
    #[serde(default)]
    pub installation: Option<Installation>,
    #[serde(default)]
    pub status: String, // "running" | "disabled" | "failed"
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Installation {
    #[serde(default)]
    pub identity: SourceIdentity,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SourceIdentity {
    #[serde(default)]
    pub registry: Option<RegistryIdentity>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RegistryIdentity {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Listing {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub repository: Option<Repository>,
    #[serde(default)]
    pub author: Option<Author>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Author {
    #[serde(default)]
    pub github: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Repository {
    pub url: String,
}

impl Listing {
    pub fn matches(&self, query: &str) -> bool {
        query.is_empty() || [&self.name, &self.id, &self.description].into_iter()
            .chain(&self.categories)
            .chain(self.author.iter().flat_map(|author| std::iter::once(&author.github).chain(&author.name)))
            .any(|field| field.to_lowercase().contains(query))
    }
}

#[derive(Default)]
pub struct Gallery {
    pub listings: Option<Vec<Listing>>,
    pub loading: bool,
    pub installing: Option<String>,
    pub error: Option<String>,
}

/// Client bundle entry returned by `plugin.catalog.get.response`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalogEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub client_bundle: Option<String>,
    #[serde(default)]
    pub client_bundle_hash: Option<String>,
}

/// Log line returned by `plugin.logs.get.response`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginLogEntry {
    #[serde(default)]
    pub sequence: u64,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub stream: String,
    #[serde(default)]
    pub message: String,
}

// ---------------------------------------------------------------------------
// 1. paseo-subscriptions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    #[serde(default)]
    pub id: String,
    #[serde(default, deserialize_with = "read_window_label")]
    pub label: String,
    #[serde(default)]
    pub used_percent: f64,
    #[serde(default)]
    pub resets_at: Option<String>,
}

/// Google writes "Gemini Models" beside "Claude and GPT models".
fn read_window_label<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    Ok(String::deserialize(from)?.replace("Gemini Models", "Gemini models"))
}

impl UsageWindow {
    /// The place in a list: hours, then the whole week, then the week of single models.
    pub fn rank(&self) -> u8 {
        let label = self.label.to_lowercase();
        if label.contains("hour") {
            0
        } else if label.trim() == "weekly" {
            1
        } else {
            2
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsage {
    #[serde(default)]
    pub fetched_at: String,
    #[serde(default)]
    pub windows: Vec<UsageWindow>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionAccount {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub family: String, // "claude" | "codex" | "pi" | "grok" | "antigravity"
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub next_agent_until: Option<String>,
    #[serde(default)]
    pub limited_until: Option<String>,
    #[serde(default)]
    pub usage: Option<AccountUsage>,
    #[serde(default)]
    pub agent_count: u32,
    #[serde(default)]
    pub auth: String,
    #[serde(default)]
    pub spent: Option<f64>,
}

impl SubscriptionAccount {
    pub fn is_api(&self) -> bool {
        self.auth == "api" || self.plan.as_deref() == Some("API key")
    }

    /// The plan by the name its provider sells it under. The provider reports some by an id.
    pub fn plan_name(&self) -> Option<String> {
        let plan = self.plan.as_deref().filter(|plan| !plan.is_empty())?;
        let known = match plan.to_ascii_lowercase().as_str() {
            "prolite" => "Pro Lite",
            "edu_plus" => "Edu Plus",
            "edu_pro" => "Edu Pro",
            "ent26" => "Enterprise",
            id if id.starts_with("self_serve_business") => "Business",
            id if id.starts_with("enterprise_cbp") => "Enterprise",
            _ => return Some(crate::state::capitalize(plan)),
        };
        Some(known.to_owned())
    }

    /// Why agents can't use the account, such as "Signed out". A limit has its own fields.
    pub fn problem(&self) -> Option<String> {
        if self.disabled || matches!(self.status.as_str(), "" | "ready" | "disabled" | "limited") {
            return None;
        }
        let words = self.status.replace('_', " ");
        let mut chars = words.chars();
        let first = chars.next()?;
        Some(first.to_uppercase().chain(chars).collect())
    }

    pub fn summary_windows(&self) -> impl Iterator<Item = &UsageWindow> {
        self.usage.iter().flat_map(|usage| &usage.windows).filter(|window| {
            self.family != "antigravity" || window.id.starts_with("agy-gemini-")
        })
    }

    pub fn max_used_percent(&self) -> Option<f64> {
        self.summary_windows()
            .map(|window| window.used_percent)
            .max_by(f64::total_cmp)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRoute {
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub pending_account_id: Option<String>,
    #[serde(default)]
    pub movable: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionsStateView {
    #[serde(default)]
    pub accounts: Vec<SubscriptionAccount>,
    #[serde(default)]
    pub agents: Vec<AgentRoute>,
    #[serde(default)]
    pub providers: BTreeMap<String, String>,
    #[serde(default)]
    pub show_composer_pill: bool,
    #[serde(default)]
    pub auto_switch: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// 2. paseo-alias
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct AliasesState {
    pub revision: String,
    pub aliases: BTreeMap<String, String>,
    pub new_name: String,
    pub new_expansion: String,
    pub filter: String,
    pub error: Option<String>,
    /// The alias whose row asks whether to remove it.
    pub removing: Option<String>,
}

const MAX_ALIAS_DEPTH: usize = 4;

/// Expands `/name args` matching `paseo-alias/shared/alias.ts` (`{args}` substitution + chaining).
pub fn expand_draft_alias(aliases: &BTreeMap<String, String>, prompt: &str) -> Option<Result<String, String>> {
    let trimmed = prompt.trim_start();
    if !trimmed.starts_with('/') {
        return None;
    }
    let (head, rest) = split_first_word(trimmed);
    let name = &head[1..];
    if !aliases.contains_key(name) {
        return None;
    }
    Some(expand_alias(aliases, name, rest))
}

pub fn expand_alias(
    aliases: &BTreeMap<String, String>,
    name: &str,
    args: &str,
) -> Result<String, String> {
    let mut current_name = name.to_owned();
    let mut current_args = args.to_owned();

    for _ in 0..MAX_ALIAS_DEPTH {
        let Some(template) = aliases.get(&current_name) else {
            return Err(format!("Unknown alias \"/{current_name}\"."));
        };
        let text = if template.contains("{args}") {
            template.replace("{args}", &current_args).trim().to_owned()
        } else if !template.is_empty() && !current_args.is_empty() {
            format!("{template} {current_args}")
        } else if !template.is_empty() {
            template.clone()
        } else {
            current_args.clone()
        };
        if text.trim().is_empty() {
            return Err(format!("/{name} needs arguments: its text is empty without them."));
        }
        let t = text.trim_start();
        if !t.starts_with('/') {
            return Ok(text);
        }
        let (head, rest) = split_first_word(t);
        let target = &head[1..];
        if target.is_empty() || !aliases.contains_key(target) {
            return Ok(text);
        }
        current_name = target.to_owned();
        current_args = rest.to_owned();
    }
    Err(format!(
        "/{name} nests more than {MAX_ALIAS_DEPTH} aliases deep; check for a cycle."
    ))
}

fn split_first_word(s: &str) -> (&str, &str) {
    match s.find(char::is_whitespace) {
        Some(idx) => (&s[..idx], s[idx..].trim_start()),
        None => (s, ""),
    }
}

pub fn validate_alias_name(name: &str) -> Result<(), String> {
    let bytes = name.as_bytes();
    if bytes.is_empty()
        || !bytes[0].is_ascii_lowercase()
        || !bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(format!(
            "\"{name}\" is not a valid alias name: use lowercase letters, digits or -, starting with a letter."
        ));
    }
    if name == "alias" {
        return Err("/alias cannot be aliased.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 3. paseo-cleanup
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanAgent {
    pub agent_id: String,
    pub session_id: String,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub running: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StuckSubagent {
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub idle_ms: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StuckAgent {
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub subagents: Vec<StuckSubagent>,
}

#[derive(Clone, Debug, Default)]
pub struct CleanupState {
    pub stuck_agents: Vec<StuckAgent>,
    pub unresolved: u32,
    pub missing_paths: Vec<String>,
    pub provider_pending: HashSet<String>,
    pub provider_checked: HashSet<String>,
    pub provider_failed: usize,
    pub scan_deadline: Option<Instant>,
    pub claude_scan_failed: bool,
    pub scanning: bool,
    pub last_message: Option<String>,
    /// Of the process sample with this revision, in this minute.
    pub long_running: ((u64, i64), Vec<LongRunning>),
}

impl CleanupState {
    pub fn total_stuck_count(&self) -> usize {
        self.stuck_agents.iter().map(|a| a.subagents.len()).sum()
    }
}

// ---------------------------------------------------------------------------
// 4. paseo-daybreak (Codex Daybreak + hardware-key eligibility)
// ---------------------------------------------------------------------------

pub const DAYBREAK_KEY: &str = "paseo-daybreak.enabled";
pub const DAYBREAK_PENDING_KEY: &str = "paseo-daybreak.pending";
pub const DAYBREAK_ERROR_KEY: &str = "paseo-daybreak.error";

/// Current Daybreak toggle state stored in a Codex agent's metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DaybreakState {
    pub enabled: bool,
    pub pending: bool,
    pub error: Option<String>,
}

/// Reads the `paseo-daybreak` metadata fields from an agent snapshot.
/// Matches `paseo-daybreak/shared/daybreak.ts`: defaults to `enabled = true` when unset.
pub fn daybreak_state(metadata: &BTreeMap<String, serde_json::Value>) -> DaybreakState {
    let enabled = metadata
        .get(DAYBREAK_KEY)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let pending = metadata
        .get(DAYBREAK_PENDING_KEY)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let error = metadata
        .get(DAYBREAK_ERROR_KEY)
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    DaybreakState {
        enabled,
        pending,
        error,
    }
}

/// Whether a Codex account has Daybreak access AND was authenticated with a hardware security key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DaybreakEligibility {
    pub account_has_daybreak: bool,
    pub hardware_key_login: bool,
    pub model_supported: bool,
}

impl DaybreakEligibility {
    pub const fn is_eligible(self) -> bool {
        self.account_has_daybreak && self.hardware_key_login && self.model_supported
    }
}

#[derive(Clone, Debug)]
struct CachedCodexEligibility {
    models_mtime: Option<std::time::SystemTime>,
    auth_mtime: Option<std::time::SystemTime>,
    account_has_daybreak: bool,
    hardware_key_login: bool,
    model_support: std::collections::HashMap<String, bool>,
}

/// The user's home, also inside a home that paseo-subscriptions manages below it.
pub(crate) fn real_user_home() -> std::path::PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    match home.to_str().and_then(|home| home.split_once("/.paseo/paseo-subscriptions/")) {
        Some((prefix, _)) if !prefix.is_empty() => std::path::PathBuf::from(prefix),
        _ => home,
    }
}

/// Resolves the `CODEX_HOME` directory for a Codex subscription account (or default `~/.codex`).
pub fn resolve_codex_home(
    account_id: Option<&str>,
    account_kind: Option<&str>,
) -> std::path::PathBuf {
    let home = real_user_home();
    if let Some(id) = account_id {
        let is_managed = account_kind == Some("managed")
            || (id != "codex-main" && id.starts_with("codex-"));
        if is_managed {
            let candidate = home
                .join(".paseo")
                .join("paseo-subscriptions")
                .join("data")
                .join("homes")
                .join(id);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    home.join(".codex")
}

fn file_mtime(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn decode_jwt_payload(token: &str) -> Option<serde_json::Value> {
    use base64::Engine as _;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(payload))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Returns true if a Codex `auth.json` token set shows hardware-key / passkey authentication.
pub fn auth_json_has_hardware_key(raw: &str) -> bool {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    let Some(tokens) = root.get("tokens").and_then(serde_json::Value::as_object) else {
        return false;
    };
    let mut amr_values: Vec<String> = Vec::new();
    for key in ["id_token", "access_token"] {
        let Some(tok) = tokens.get(key).and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(claims) = decode_jwt_payload(tok) else {
            continue;
        };
        let extract = |arr: Option<&Vec<serde_json::Value>>, out: &mut Vec<String>| {
            if let Some(items) = arr {
                for v in items {
                    if let Some(s) = v.as_str() {
                        out.push(s.to_ascii_lowercase());
                    }
                }
            }
        };
        extract(claims.get("amr").and_then(serde_json::Value::as_array), &mut amr_values);
        if let Some(auth_claim) = claims.get("https://api.openai.com/auth") {
            extract(
                auth_claim.get("amr").and_then(serde_json::Value::as_array),
                &mut amr_values,
            );
        }
    }
    amr_values.iter().any(|m| {
        m.contains("passkey")
            || m.contains("hwk")
            || m.contains("fido")
            || m.contains("webauthn")
            || m.contains("hardware_key")
            || m.contains("security_key")
    })
}

/// Parses Codex `models_cache.json` to find which models advertise Daybreak availability.
pub fn parse_models_cache_daybreak(raw: &str) -> (bool, std::collections::HashMap<String, bool>) {
    let mut map = std::collections::HashMap::new();
    let Ok(root) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (false, map);
    };
    let Some(models) = root.get("models").and_then(serde_json::Value::as_array) else {
        return (false, map);
    };
    let mut any_available = false;
    for model in models {
        let Some(slug) = model.get("slug").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let ap = model.get("available_access_programs");
        let avail = ap
            .and_then(|v| v.get("daybreak_availability"))
            .and_then(serde_json::Value::as_str)
            == Some("available");
        let cyber_db = ap
            .and_then(|v| v.get("cyber"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .any(|s| s.to_ascii_lowercase().contains("daybreak"))
            });
        let supported = avail || cyber_db;
        any_available |= supported;
        map.insert(slug.to_ascii_lowercase(), supported);
    }
    (any_available, map)
}

/// Checks whether the active Codex account has Daybreak entitlement, hardware-key login, and model
/// compatibility. Cached per thread with a TTL and mtime validation, so that keystrokes and frames
/// do not each call `stat()`.
pub fn check_codex_daybreak_eligibility(
    account_id: Option<&str>,
    account_kind: Option<&str>,
    model_id: Option<&str>,
) -> DaybreakEligibility {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    const STAT_TTL: Duration = Duration::from_secs(5);

    struct TtlEntry {
        checked_at: Instant,
        codex_home: std::path::PathBuf,
        cached: CachedCodexEligibility,
    }

    thread_local! {
        static CACHE: RefCell<HashMap<(Option<String>, Option<String>), TtlEntry>> =
            RefCell::new(HashMap::new());
    }

    let lookup_key = (
        account_id.map(str::to_owned),
        account_kind.map(str::to_owned),
    );
    let now = Instant::now();

    CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let entry = match guard.get_mut(&lookup_key) {
            Some(existing) if now.duration_since(existing.checked_at) < STAT_TTL => &existing.cached,
            Some(existing) => {
                let models_path = existing.codex_home.join("models_cache.json");
                let auth_path = existing.codex_home.join("auth.json");
                let models_mtime = file_mtime(&models_path);
                let auth_mtime = file_mtime(&auth_path);
                if existing.cached.models_mtime != models_mtime
                    || existing.cached.auth_mtime != auth_mtime
                {
                    let (account_has_daybreak, model_support) =
                        std::fs::read_to_string(&models_path)
                            .map(|raw| parse_models_cache_daybreak(&raw))
                            .unwrap_or_default();
                    let hardware_key_login = std::fs::read_to_string(&auth_path)
                        .map(|raw| auth_json_has_hardware_key(&raw))
                        .unwrap_or(false);
                    existing.cached = CachedCodexEligibility {
                        models_mtime,
                        auth_mtime,
                        account_has_daybreak,
                        hardware_key_login,
                        model_support,
                    };
                }
                existing.checked_at = now;
                &existing.cached
            }
            None => {
                let codex_home = resolve_codex_home(account_id, account_kind);
                let models_path = codex_home.join("models_cache.json");
                let auth_path = codex_home.join("auth.json");
                let models_mtime = file_mtime(&models_path);
                let auth_mtime = file_mtime(&auth_path);
                let (account_has_daybreak, model_support) = std::fs::read_to_string(&models_path)
                    .map(|raw| parse_models_cache_daybreak(&raw))
                    .unwrap_or_default();
                let hardware_key_login = std::fs::read_to_string(&auth_path)
                    .map(|raw| auth_json_has_hardware_key(&raw))
                    .unwrap_or(false);
                let fresh = TtlEntry {
                    checked_at: now,
                    codex_home,
                    cached: CachedCodexEligibility {
                        models_mtime,
                        auth_mtime,
                        account_has_daybreak,
                        hardware_key_login,
                        model_support,
                    },
                };
                &guard.entry(lookup_key).or_insert(fresh).cached
            }
        };

        let model_supported = match model_id {
            Some(id) if !id.is_empty() => {
                let norm = id
                    .rsplit('/')
                    .next()
                    .unwrap_or(id)
                    .to_ascii_lowercase();
                entry.model_support.get(&norm).copied().unwrap_or(true)
            }
            _ => true,
        };

        DaybreakEligibility {
            account_has_daybreak: entry.account_has_daybreak,
            hardware_key_login: entry.hardware_key_login,
            model_supported,
        }
    })
}

#[cfg(test)]
mod daybreak_tests {
    use super::*;
    use base64::Engine as _;

    fn fake_jwt(payload: serde_json::Value) -> String {
        let header = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
        let body = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(payload.to_string().as_bytes());
        format!("{header}.{body}.sig")
    }

    #[test]
    fn detects_hardware_key_amr_in_id_and_access_tokens() {
        let with_passkey = serde_json::json!({
            "tokens": {
                "id_token": fake_jwt(serde_json::json!({
                    "amr": ["urn:openai:amr:google", "urn:openai:amr:passkey", "mfa"]
                }))
            }
        })
        .to_string();
        assert!(auth_json_has_hardware_key(&with_passkey));

        let without_hwk = serde_json::json!({
            "tokens": {
                "id_token": fake_jwt(serde_json::json!({
                    "amr": ["pwd", "otp"]
                }))
            }
        })
        .to_string();
        assert!(!auth_json_has_hardware_key(&without_hwk));

        let api_key_only = serde_json::json!({ "OPENAI_API_KEY": "sk-test" }).to_string();
        assert!(!auth_json_has_hardware_key(&api_key_only));
    }

    #[test]
    fn parses_models_cache_daybreak_availability() {
        let cache = serde_json::json!({
            "models": [
                {
                    "slug": "gpt-6-sol",
                    "available_access_programs": {
                        "cyber": ["standard", "daybreak_blue"],
                        "daybreak_availability": "available"
                    }
                },
                {
                    "slug": "gpt-6.3-astra",
                    "available_access_programs": {
                        "cyber": ["standard"],
                        "daybreak_availability": "unavailable_for_model"
                    }
                }
            ]
        })
        .to_string();
        let (has_db, map) = parse_models_cache_daybreak(&cache);
        assert!(has_db);
        assert_eq!(map.get("gpt-6-sol"), Some(&true));
        assert_eq!(map.get("gpt-6.3-astra"), Some(&false));
    }
}

#[cfg(test)]
mod quota_tests {
    use super::*;

    #[test]
    fn plans_have_the_names_they_are_sold_under() {
        let name = |plan: &str| {
            let account = SubscriptionAccount { plan: Some(plan.to_owned()), ..Default::default() };
            account.plan_name()
        };
        assert_eq!(name("pro").as_deref(), Some("Pro"));
        assert_eq!(name("prolite").as_deref(), Some("Pro Lite"));
        assert_eq!(name("self_serve_business_usage_based").as_deref(), Some("Business"));
        assert_eq!(name("API key").as_deref(), Some("API key"));
        assert_eq!(name(""), None);
    }

    #[test]
    fn antigravity_summary_uses_gemini_quota() {
        let mut account: SubscriptionAccount = serde_json::from_value(serde_json::json!({
            "family": "antigravity",
            "usage": {"windows": [
                {"id": "agy-claude-and-gpt-weekly", "usedPercent": 100},
                {"id": "agy-gemini-models-weekly", "usedPercent": 24}
            ]}
        })).unwrap();
        assert_eq!(account.max_used_percent(), Some(24.0));
        account.usage.as_mut().unwrap().windows.pop();
        assert_eq!(account.max_used_percent(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_of_models_are_written_alike() {
        let label = |label: &str| {
            let window = serde_json::json!({ "id": "w", "label": label });
            serde_json::from_value::<UsageWindow>(window).expect("a window").label
        };
        assert_eq!(label("Weekly · Gemini Models"), "Weekly · Gemini models");
        assert_eq!(label("Weekly · Claude and GPT models"), "Weekly · Claude and GPT models");
    }
}
