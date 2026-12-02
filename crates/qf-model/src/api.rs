//! Loopback API v1 schema shared by the engine, the CLI and (by documentation) the Mod.
//! All bodies are JSON with camelCase keys. Every request carries `x-quayflow-token`.
//! Mutating requests may carry `requestId`; a repeated id returns the first response.

use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloRequest {
    pub protocol: u32,
    #[serde(default)]
    pub mod_version: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub headless: bool,
    #[serde(default)]
    pub claude_version: Option<String>,
    /// Linux: the interactive session's desktop variables (`qf_adapter::process::DESKTOP_VARS`:
    /// display, session bus, `XDG_*`, `BROWSER`), so a sign-in or Open New
    /// Session window opens on the person's desktop even when the engine started without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<std::collections::BTreeMap<String, String>>,
    /// The session's `CLAUDE_CONFIG_DIR` exactly as set (`None` when unset). On macOS Claude
    /// names its Keychain item after this exact text, so the engine checks that the session
    /// reads the item Quayflow writes. Not logged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    /// The session's `CLAUDE_SECURESTORAGE_CONFIG_DIR` exactly as set (`None` when unset): a
    /// login store outside the configuration folder, which Quayflow does not switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secure_storage_dir: Option<String>,
}

/// `GET /v1/ready?wait=<s>`: whether the engine has finished its first round (usage polled,
/// first decisions made) since it started.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyResponse {
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloResponse {
    pub compatible: bool,
    pub protocol: u32,
    pub accepted_protocols: Vec<u32>,
    pub engine_version: String,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: String,
    /// "info" | "warn" | "error"
    pub level: String,
    /// Machine kind, for example "unknown_login", "other_switcher", "paused", "incompatible_version",
    /// "managed_login", "d_org_enabled", "group_conflict", "adoption_mismatch", "vault_error",
    /// "refresh_rejected", "suggestion", "keychain_mismatch".
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub persistent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageView {
    #[serde(default)]
    pub binding: Option<Window>,
    pub windows: Vec<Window>,
    pub age_s: i64,
    pub fresh: bool,
    pub source: String,
    /// Weekly score in percent per day (7d room left over the time to its reset, at least 5 h;
    /// see `qf_policy::weekly_score`). Only for a fresh reading with a 7d window and a future
    /// reset; never from a stale one.
    #[serde(default)]
    pub weekly_per_day: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Eligibility {
    pub eligible: bool,
    /// Why not (or why it is the pick), with timestamps where relevant.
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub id: AccountId,
    pub label: String,
    pub kind: AccountKind,
    #[serde(default)]
    pub subscription: Option<String>,
    pub health: Health,
    pub groups: Vec<String>,
    /// Environments where this account is the live login.
    pub live_in: Vec<EnvId>,
    #[serde(default)]
    pub usage: Option<UsageView>,
    /// Why there is no usage (stale token, rate-limited endpoint, not observed yet).
    #[serde(default)]
    pub usage_note: Option<String>,
    #[serde(default)]
    pub eligibility: Option<Eligibility>,
    #[serde(default)]
    pub unavailable_models: Vec<String>,
    #[serde(default)]
    pub rank: Option<Rank>,
    /// Opaque organization hash and its local display name.
    pub org: String,
    #[serde(default)]
    pub org_name: Option<String>,
    /// When the account was added to Quayflow.
    #[serde(default)]
    pub registered_at: i64,
    /// When the user last signed in to it through Quayflow (unknown for sign-ins before 0.5.0).
    #[serde(default)]
    pub signed_in_at: Option<i64>,
    /// When the sign-in service last issued new tokens for it: the last proof the sign-in works.
    /// A refresh token has no published expiry, so this is all that can be known ahead of a refusal.
    #[serde(default)]
    pub renewed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    #[serde(flatten)]
    pub group: Group,
    pub is_default: bool,
    pub mixed: bool,
    pub mixed_covered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveLogin {
    #[serde(default)]
    pub account: Option<AccountId>,
    pub known: bool,
    #[serde(default)]
    pub label: Option<String>,
    /// No login at all in the environment (signed out).
    #[serde(default)]
    pub signed_out: bool,
    #[serde(default)]
    pub kind: Option<AccountKind>,
    #[serde(default)]
    pub subscription: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InPlace {
    pub allowed: bool,
    pub reason: String,
    /// Oldest running Claude version governing this environment.
    #[serde(default)]
    pub governing_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvView {
    pub id: EnvId,
    pub config_dir: String,
    pub live: LiveLogin,
    /// Effective mode (most restrictive of the governing groups).
    pub mode: Mode,
    pub governing_groups: Vec<String>,
    pub in_place: InPlace,
    pub managed: ManagedLogin,
    /// Display names of the enforced organizations, where a registered account belongs to them.
    #[serde(default)]
    pub managed_org_names: Vec<String>,
    #[serde(default)]
    pub transition: Option<Transition>,
    #[serde(default)]
    pub last_switch: Option<Transition>,
    #[serde(default)]
    pub pin: Option<Pin>,
    #[serde(default)]
    pub suggestion: Option<Suggestion>,
    pub adoption: Vec<ClientAdoption>,
    pub sessions: Vec<SessionInfo>,
    /// Current decision explanation.
    pub decision: String,
    pub automation_paused: bool,
    #[serde(default)]
    pub paused_reason: Option<String>,
    /// What pauses automation: "user" (/quay pause), "hold" (an unresolved switch; resume
    /// lifts it), "repair" (inconsistent login files; a switch repairs them), "signed_out",
    /// "unknown_login", "other_switcher", "incompatible". Only "user" and "hold" end on resume.
    #[serde(default)]
    pub paused_by: Option<String>,
    pub notices: Vec<Notice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub session_id: String,
    pub env: EnvId,
    pub group: String,
    /// "assigned" (trusted project assignment) or "default".
    pub group_source: String,
    /// Account this session's last verified request used.
    #[serde(default)]
    pub verified_account: Option<AccountId>,
    #[serde(default)]
    pub verified_at: Option<i64>,
    #[serde(default)]
    pub adoption: Option<ClientAdoption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    pub version: String,
    pub protocol: u32,
    pub pid: u32,
    pub started_at: i64,
    pub data_dir: String,
    /// How to verify the build ("not code-signed; verify with the release's SHA256SUMS ...") plus its SHA-256.
    pub integrity: String,
    pub exe_sha256: String,
    /// Set only in simulation mode (`QUAYFLOW_SIM_API`): the fake API origin in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    pub ts: i64,
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneView {
    pub name: String,
    pub config_dir: String,
    #[serde(default)]
    pub live: Option<AccountId>,
    /// The live account's label, for people (CLI and pane).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_label: Option<String>,
    pub links_ok: bool,
    pub link_detail: Vec<String>,
    pub canary_passed: bool,
    pub sessions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateView {
    pub engine: EngineInfo,
    pub onboarded: bool,
    pub consents: Consents,
    #[serde(default)]
    pub session: Option<SessionView>,
    pub envs: Vec<EnvView>,
    pub accounts: Vec<AccountView>,
    pub groups: Vec<GroupView>,
    pub default_group: String,
    pub projects: Vec<ProjectAssignment>,
    pub tuning: Tuning,
    pub compat: Vec<CompatRecord>,
    pub d_org: DOrgSetting,
    pub lanes: Vec<LaneView>,
    pub activity: Vec<ActivityItem>,
    /// Event sequence number at the time of this snapshot (for /v1/events?since=).
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineEvent {
    pub seq: u64,
    pub ts: i64,
    /// "state" | "suggestion" | "switched" | "adoption" | "notice" | "transition"
    pub kind: String,
    #[serde(default)]
    pub env: Option<EnvId>,
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventsResponse {
    pub seq: u64,
    pub events: Vec<EngineEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SwitchRequest {
    /// Account id or label.
    pub to: String,
    #[serde(default)]
    pub env: Option<EnvId>,
    #[serde(default)]
    pub session_id: Option<String>,
    /// Prefer a moment with no busy session (bounded by idleWaitS).
    #[serde(default)]
    pub idle_wait: bool,
    #[serde(default)]
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SwitchResponse {
    pub ok: bool,
    #[serde(default)]
    pub transition: Option<Transition>,
    /// Why it was refused, or a note ("already live").
    #[serde(default)]
    pub message: Option<String>,
    /// Session that blocks the switch (group conflict), for the lane offer.
    #[serde(default)]
    pub blocked_by: Option<SessionInfo>,
}

/// Rate-limit entry as `$.session.usage().rateLimits` reports it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRateLimit {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub percent_used: Option<f64>,
    /// Epoch ms or RFC 3339 as the client reports it.
    #[serde(default)]
    pub resets_at: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepReport {
    pub session_id: String,
    #[serde(default)]
    pub turn_id: Option<String>,
    #[serde(default)]
    pub index: Option<u64>,
    #[serde(default)]
    pub agent_id: Option<String>,
    pub ok: bool,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub rate_limits: Vec<SessionRateLimit>,
    /// When the client started this request (ms since the epoch, same machine clock). A request
    /// that started before a switch was written is in flight and finishes on the previous
    /// account by design (FR-11); it is not evidence about adoption (FR-13).
    #[serde(default)]
    pub started_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepResponse {
    /// The Mod should read the identity its last request used and report it (/v1/adoption).
    pub verify: bool,
    #[serde(default)]
    pub transition: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionReport {
    pub session_id: String,
    /// Identity hash the Mod computed from the profile lookup; None when the lookup failed.
    #[serde(default)]
    pub account: Option<AccountId>,
    #[serde(default)]
    pub transition: Option<String>,
    /// Start time of the request whose identity this is (see [`StepReport::started_at`]).
    #[serde(default)]
    pub started_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RecoverRequest {
    pub session_id: String,
    #[serde(default)]
    pub turn_id: Option<String>,
    #[serde(default)]
    pub index: Option<u64>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub simulated: bool,
    #[serde(default)]
    pub rate_limits: Vec<SessionRateLimit>,
    /// Sanitized error class if the Mod could read one ("model_not_found", "rate_limit", ...).
    #[serde(default)]
    pub error_kind: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RecoverResponse {
    /// Retry the same request once.
    pub retry: bool,
    pub switched: bool,
    #[serde(default)]
    pub to: Option<AccountId>,
    #[serde(default)]
    pub to_label: Option<String>,
    pub why: String,
    #[serde(default)]
    pub transition: Option<String>,
    /// Every approved account was at its limit: when the soonest one is available (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_at: Option<i64>,
    /// With a switch: how long after it (s) a concurrent failure is retried on it
    /// (`concurrentWindowS`), so the Mod shares it within the same window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_window_s: Option<u64>,
    /// The failure was found not to be a usage limit (journaled as `notLimit`; not sent).
    #[serde(skip)]
    pub not_limit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FailureShape {
    pub session_id: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub answer_empty: bool,
    #[serde(default)]
    pub tool_uses: u32,
    #[serde(default)]
    pub has_usage: bool,
    #[serde(default)]
    pub error_kind: Option<String>,
    /// Top-level field names of the result (no values).
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub rate_limits: Vec<SessionRateLimit>,
    #[serde(default)]
    pub simulated: bool,
    /// The subagent or teammate whose request failed (none: the main thread).
    #[serde(default)]
    pub agent_id: Option<String>,
    /// Set when the Mod could not take this failure to the engine as it happened, and posts it
    /// once the link is back: `link_off`, `aborted`, or `retried_locally`
    /// (it shared a recovery it already had, see the Mod's `shareLocally`).
    #[serde(default)]
    pub skipped: Option<String>,
    /// When the request failed (ms since the epoch), for a failure posted later.
    #[serde(default)]
    pub failed_at: Option<i64>,
}

/// An id the Mod sends (a subagent or teammate id), as it may be logged: letters, digits, `-` and
/// `_`, at most 64 characters; anything else is logged as `other`, so no free text reaches the log.
pub fn log_tag(s: &str) -> &str {
    let ok = !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok {
        s
    } else {
        "other"
    }
}

/// The reasons a Mod may give in [`FailureShape::skipped`]; anything else is logged as `other`.
pub const SKIPPED_REASONS: [&str; 3] = ["link_off", "aborted", "retried_locally"];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OkResponse {
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
}

impl OkResponse {
    pub fn ok(msg: impl Into<String>) -> Self {
        OkResponse {
            ok: true,
            message: Some(msg.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub error: String,
    /// Machine code: "bad_token", "invalid", "not_found", "refused", "needs_disclosure",
    /// "needs_approval", "in_progress", "vault", "internal".
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SigninStatus {
    pub id: String,
    /// "waiting" | "ready" | "failed" | "cancelled" | "saved"
    pub state: String,
    pub config_dir: String,
    /// The command the user can run when no window could be opened.
    pub command: String,
    #[serde(default)]
    pub identity: Option<SigninIdentity>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SigninIdentity {
    pub account: AccountId,
    pub kind: AccountKind,
    #[serde(default)]
    pub subscription: Option<String>,
    /// Already registered under this label (duplicate).
    #[serde(default)]
    pub duplicate_of: Option<String>,
    /// Reauthentication expected a different identity.
    #[serde(default)]
    pub unexpected: bool,
    /// Display name from the profile, shown once for review; never stored.
    #[serde(default)]
    pub display: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChangeResponse {
    pub ok: bool,
    /// The change would mix identities and needs the one-time disclosure accepted.
    #[serde(default)]
    pub needs_disclosure: bool,
    #[serde(default)]
    pub disclosure: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffResponse {
    pub ok: bool,
    pub file_count: usize,
    /// Exact command that resumes the session under the destination environment.
    pub command: String,
    #[serde(default)]
    pub launched: bool,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportResponse {
    pub path: String,
    pub preview: String,
}

/// A support report built for review and not saved yet (`POST /v1/report/preview`).
/// `POST /v1/report/save` with the same `id` saves exactly this text.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportPreview {
    pub id: String,
    /// The whole sanitized report, as it would be saved.
    pub text: String,
}

/// One account in the "Why this account?" explanation of an environment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateView {
    pub account: AccountId,
    /// "live" | "eligible" | "excluded" | "unknown" (no fresh observation: never read as 0%).
    pub status: String,
    pub reason: String,
    /// Binding window for the session's model, from the latest observation (any age).
    #[serde(default)]
    pub pct: Option<f64>,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub age_s: Option<i64>,
    pub fresh: bool,
    /// Latest reset among the windows at or above the hard limit (when the account is
    /// exhausted and every such reset is known).
    #[serde(default)]
    pub available_at: Option<i64>,
    /// At or above the hard limit in a window that applies.
    pub exhausted: bool,
    /// Usage endpoint state: why the last poll failed, the backoff and the next scheduled check.
    #[serde(default)]
    pub endpoint_note: Option<String>,
    #[serde(default)]
    pub backoff_s: Option<i64>,
    #[serde(default)]
    pub next_check_at: Option<i64>,
}

/// `GET /v1/explain`: the inputs of the proactive decision for one environment, as the
/// engine sees them now. Read-only; it never changes a decision.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainView {
    pub env: EnvId,
    pub mode: Mode,
    pub governing_groups: Vec<String>,
    pub threshold: f64,
    pub margin: f64,
    pub cooldown_s: u64,
    /// Seconds left of the proactive cooldown after the last switch (0 when elapsed).
    pub cooldown_left_s: i64,
    pub hard_limit_pct: f64,
    #[serde(default)]
    pub live: Option<AccountId>,
    /// The Preferred (home) account of every governing group, when they agree.
    #[serde(default)]
    pub home: Option<AccountId>,
    /// "none" | "home" (live is home) | "ready" | "deferred_pin" | "deferred_closing" | "deferred_cooldown" | "away".
    pub home_state: String,
    pub home_detail: String,
    pub pinned: bool,
    /// Every eligible account and the live one are at or above the hard limit.
    pub all_exhausted: bool,
    /// The account recovery would pick when all are exhausted (soonest available).
    #[serde(default)]
    pub soonest: Option<AccountId>,
    pub decision: String,
    pub candidates: Vec<CandidateView>,
}

/// `GET /v1/identity`: the full identity of a login, for local review only (never stored
/// by the engine, never logged, never in a report).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityView {
    pub account: AccountId,
    pub kind: AccountKind,
    #[serde(default)]
    pub subscription: Option<String>,
    /// E-mail address or display name from the local login record.
    #[serde(default)]
    pub display: Option<String>,
    #[serde(default)]
    pub org_name: Option<String>,
}

/// `GET /v1/handoff/check`: what a full-history move would do, named before it is committed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffCheck {
    pub to_env: EnvId,
    /// The destination's registered login (none: it cannot receive a session yet).
    #[serde(default)]
    pub to_login: Option<AccountId>,
    /// The session is running (same-terminal replacement needs a running session).
    pub running: bool,
    /// Name of the shell the session runs in, when it can be told.
    #[serde(default)]
    pub shell: Option<String>,
    /// The shell is PowerShell 7 or Windows PowerShell 5.1.
    pub shell_supported: bool,
    /// The prompt hook was installed (`quayflow shell install`).
    pub prompt_hook: bool,
    /// Why the move cannot be made now, if it cannot.
    #[serde(default)]
    pub blocked: Option<String>,
}

/// `GET /v1/operations`: recent transitions with their sanitized journal trail.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationView {
    pub id: String,
    pub ts: i64,
    #[serde(default)]
    pub env: Option<String>,
    #[serde(default)]
    pub how: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    /// Last recorded stage ("requested", "applying", "written", "ended: failed", ...).
    pub stage: String,
    /// Journal records of this operation (opaque ids and sanitized reasons only).
    pub records: Vec<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recover_request_minimal() {
        let r: RecoverRequest =
            serde_json::from_str(r#"{"sessionId":"s","rateLimits":[{"kind":"five_hour","percentUsed":100}]}"#).unwrap();
        assert_eq!(r.rate_limits[0].percent_used, Some(100.0));
        assert!(!r.simulated);
    }
}
