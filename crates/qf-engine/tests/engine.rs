//! Engine scenarios against a fake Claude environment (temporary folders, real DPAPI vault,
//! no network). Real-login behavior is covered by the owner-run scripts in tests/e2e.

use qf_adapter::Env;
use qf_engine::{DataDir, Engine, Shared};
use qf_model::api::*;
use qf_model::*;
use serde_json::json;
use std::path::Path;

struct World {
    _dir: tempfile::TempDir,
    env: Env,
    dd: DataDir,
}

const VERSION: &str = "9.9.9";

fn login_files(env: &Env, uuid: &str, token: &str, sub: &str) {
    std::fs::create_dir_all(&env.config_dir).unwrap();
    let creds = json!({"claudeAiOauth": {"accessToken": format!("sk-ant-oat-{token}"), "refreshToken": format!("sk-ant-ort-{token}"), "expiresAt": 9_999_999_999_999i64, "subscriptionType": sub}});
    std::fs::write(env.credentials(), creds.to_string()).unwrap();
    let mut cfg: serde_json::Value = std::fs::read_to_string(&env.claude_json)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(json!({"numStartups": 1}));
    cfg["oauthAccount"] = json!({"accountUuid": uuid, "organizationUuid": format!("org-{uuid}")});
    std::fs::write(&env.claude_json, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
}

fn session_file(env: &Env, sid: &str, cwd: &str, status: &str) {
    std::fs::create_dir_all(env.sessions_dir()).unwrap();
    let pid = std::process::id();
    std::fs::write(
        env.sessions_dir().join(format!("{pid}.json")),
        json!({"pid": pid, "sessionId": sid, "cwd": cwd, "version": VERSION, "status": status, "kind": "interactive"})
            .to_string(),
    )
    .unwrap();
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let env = Env::default_at(&dir.path().join("home"));
    let dd = DataDir::at(&dir.path().join("qf"));
    dd.ensure().unwrap();
    // A passing static check for the fake Claude version.
    let rec = CompatRecord {
        version: VERSION.into(),
        checked_at: 0,
        static_pass: true,
        static_detail: vec![],
        live_pass: None,
        live_detail: None,
    };
    std::fs::write(
        dd.compat_dir().join(format!("{VERSION}.json")),
        serde_json::to_string(&rec).unwrap(),
    )
    .unwrap();
    World { _dir: dir, env, dd }
}

const SID: &str = "11111111-2222-4333-8444-555555555555";

/// Two registered accounts: "org" (live) and "personal", both in Default.
fn engine_with_accounts(w: &World) -> Shared {
    login_files(&w.env, "uuid-personal", "P1", "max");
    session_file(&w.env, SID, "C:\\proj", "idle");
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    e.onboarding(
        &json!({"credentialStorage": true, "terms": true, "engineStart": true}),
        true,
    )
    .unwrap();
    e.register(None, "personal", "Default", false).unwrap();
    login_files(&w.env, "uuid-org", "O1", "team");
    e.watch();
    // Mixed identities: the disclosure is required once, then recorded.
    let err = e.register(None, "org", "Default", false).unwrap_err();
    assert_eq!(err.code, "needs_disclosure");
    assert!(err.message.contains("organization") && err.message.contains("personal"));
    e.register(None, "org", "Default", true).unwrap();
    e.tick();
    e
}

fn id(uuid: &str) -> AccountId {
    AccountId::from_uuid(uuid)
}

fn live(env: &Env) -> Option<String> {
    qf_adapter::read_identity(env)
}

fn set_obs(e: &Shared, uuid: &str, pct: f64, resets_in_ms: Option<i64>) {
    let mut inner = e.lock();
    let now = time::now_ms();
    qf_engine::core::merge_observation(
        &mut inner.observations,
        Observation {
            account: id(uuid),
            ts: now,
            windows: vec![Window {
                key: "5h".into(),
                pct,
                resets_at: resets_in_ms.map(|d| now + d),
            }],
            source: "engine".into(),
            carried_since: None,
        },
        false,
    );
}

fn set_windows(e: &Shared, uuid: &str, windows: &[(&str, f64, Option<i64>)]) {
    let mut inner = e.lock();
    let now = time::now_ms();
    qf_engine::core::merge_observation(
        &mut inner.observations,
        Observation {
            account: id(uuid),
            ts: now,
            windows: windows
                .iter()
                .map(|(key, pct, reset)| Window {
                    key: (*key).into(),
                    pct: *pct,
                    resets_at: reset.map(|d| now + d),
                })
                .collect(),
            source: "engine".into(),
            carried_since: None,
        },
        false,
    );
}

fn set_mode(e: &Shared, mode: &str) {
    e.group_op(
        "mode",
        &json!({"group": "Default", "mode": mode, "approveAutomatic": true}),
    )
    .unwrap();
}

#[test]
fn register_requires_consent_and_group() {
    let w = world();
    login_files(&w.env, "uuid-a", "A", "max");
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    assert_eq!(e.register(None, "a", "Default", false).unwrap_err().code, "refused");
    e.onboarding(&json!({"credentialStorage": true, "terms": true}), true)
        .unwrap();
    assert_eq!(e.register(None, "a", "Nope", false).unwrap_err().code, "invalid");
    e.register(None, "a", "Default", false).unwrap();
    // Duplicate is not extra capacity.
    let (_, note) = e.register(None, "again", "Default", false).unwrap();
    assert!(note.unwrap().contains("already registered"));
    // Registration never switches and never changes a mode (a new Default group starts in Automatic).
    assert_eq!(live(&w.env).as_deref(), Some("uuid-a"));
    assert_eq!(e.lock().config.groups[0].mode, Mode::Automatic);
    // Vault holds no plaintext.
    let vault_text = std::fs::read_to_string(w.dd.vault().join(format!("{}.{}", id("uuid-a"), qf_vault::EXT))).unwrap();
    assert!(!vault_text.contains("sk-ant"));
}

#[test]
fn manual_switch_pins_and_tracks_adoption() {
    let w = world();
    let e = engine_with_accounts(&w);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap();
    assert_eq!(t.state, TransitionState::VerifyingAdoption);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    // Other keys untouched; the outgoing org login was captured, not lost.
    let cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&w.env.claude_json).unwrap()).unwrap();
    assert_eq!(cfg["numStartups"], 1);
    let st = e.state_view(Some(SID), None);
    let env = &st.envs[0];
    assert!(env.pin.is_some(), "manual switch pins");
    assert_eq!(env.adoption[0].state, AdoptionState::PendingNextRequest);
    // First request after the write: the Mod is asked to verify, then reports.
    let r = e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        ..Default::default()
    });
    assert!(r.verify);
    e.adoption(&AdoptionReport {
        session_id: SID.into(),
        account: Some(id("uuid-personal")),
        transition: r.transition,
        ..Default::default()
    })
    .unwrap();
    let st = e.state_view(Some(SID), None);
    assert_eq!(st.envs[0].adoption[0].state, AdoptionState::Adopted);
    assert_eq!(
        st.envs[0].transition.as_ref().unwrap().state,
        TransitionState::Completed
    );
    assert_eq!(st.session.unwrap().verified_account, Some(id("uuid-personal")));
    // Nothing more to verify.
    assert!(
        !e.step(&StepReport {
            session_id: SID.into(),
            ok: true,
            ..Default::default()
        })
        .verify
    );
    // The watcher sees our own write, not an external change.
    e.watch();
    assert!(!e.lock().envs[&EnvId::default_env()].other_switcher);
}

#[test]
fn request_in_flight_at_the_switch_is_not_adoption_evidence() {
    let w = world();
    let e = engine_with_accounts(&w);
    let before = qf_model::time::now_ms() - 5_000;
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-personal"),
        SwitchHow::Manual,
        "test",
        false,
        true,
    )
    .unwrap();
    // A request that started before the write finishes on the old account: no verification asked.
    let r = e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        started_at: Some(before),
        ..Default::default()
    });
    assert!(!r.verify, "in-flight request is not checked");
    // Even if its identity arrives (live canary), it does not decide adoption.
    let m = e
        .adoption(&AdoptionReport {
            session_id: SID.into(),
            account: Some(id("uuid-org")),
            transition: None,
            started_at: Some(before),
        })
        .unwrap();
    assert!(m.contains("in flight"), "{m}");
    let st = e.state_view(Some(SID), None);
    assert_eq!(st.envs[0].adoption[0].state, AdoptionState::PendingNextRequest);
    assert!(st.envs[0].in_place.allowed, "in-place switching stays on");
    // The next request, started after the write, is the evidence.
    let after = qf_model::time::now_ms();
    let r = e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        started_at: Some(after),
        ..Default::default()
    });
    assert!(r.verify);
    e.adoption(&AdoptionReport {
        session_id: SID.into(),
        account: Some(id("uuid-personal")),
        transition: r.transition,
        started_at: Some(after),
    })
    .unwrap();
    assert_eq!(
        e.state_view(Some(SID), None).envs[0].adoption[0].state,
        AdoptionState::Adopted
    );
}

#[test]
fn adoption_mismatch_disables_in_place_for_the_version() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-personal"),
        SwitchHow::Manual,
        "test",
        false,
        true,
    )
    .unwrap();
    let r = e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        ..Default::default()
    });
    assert_eq!(
        e.adoption(&AdoptionReport {
            session_id: SID.into(),
            account: Some(id("uuid-org")),
            transition: r.transition,
            ..Default::default()
        })
        .unwrap(),
        "mismatch"
    );
    e.tick();
    let st = e.state_view(None, None);
    assert!(!st.envs[0].in_place.allowed);
    assert!(st
        .compat
        .iter()
        .any(|c| c.version == VERSION && c.live_pass == Some(false)));
    let refused = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-org"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap_err();
    assert!(refused.message.contains("disabled"));
    // The live canary can still run: it is how the version is checked again.
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-org"),
            SwitchHow::Canary,
            "version canary",
            false,
            true,
        )
        .unwrap();
    assert!(t.state.written());
}

#[test]
fn unpin_during_an_in_flight_switch_is_not_lost() {
    let w = world();
    let e = engine_with_accounts(&w);
    {
        let mut inner = e.lock();
        inner.config.tuning.lock_wait_s = 5;
    }
    // Claude holds its refresh lock, so the switch waits in flight.
    std::fs::create_dir(w.env.refresh_lock()).unwrap();
    let e2 = e.clone();
    let switch = std::thread::spawn(move || {
        e2.start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap()
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !e.lock().envs[&EnvId::default_env()].blocking_transition() {
        assert!(std::time::Instant::now() < deadline, "switch never started");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    e.unpin(&EnvId::default_env());
    std::fs::remove_dir(w.env.refresh_lock()).unwrap();
    let t = switch.join().unwrap();
    assert_eq!(t.state, TransitionState::VerifyingAdoption);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    assert!(
        e.state_view(None, None).envs[0].pin.is_none(),
        "the unpin given mid-switch holds"
    );
}

#[test]
fn held_lock_leaves_login_unchanged() {
    let w = world();
    let e = engine_with_accounts(&w);
    {
        let mut inner = e.lock();
        inner.config.tuning.lock_wait_s = 1;
    }
    std::fs::create_dir(w.env.refresh_lock()).unwrap();
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap();
    assert_eq!(t.state, TransitionState::Failed);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
    std::fs::remove_dir(w.env.refresh_lock()).unwrap();
}

#[test]
fn recovery_automatic_switches_once_and_retries_once() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    set_obs(&e, "uuid-personal", 10.0, None);
    let req = |idx: u64| RecoverRequest {
        session_id: SID.into(),
        turn_id: Some("t".into()),
        index: Some(idx),
        rate_limits: vec![SessionRateLimit {
            kind: Some("five_hour".into()),
            percent_used: Some(100.0),
            resets_at: None,
        }],
        ..Default::default()
    };
    let r = e.recover(&req(1));
    assert!(r.retry && r.switched, "{}", r.why);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    // What is left of the share window since the switch was written.
    assert!(
        r.share_window_s.is_some_and(|s| s > 0 && s <= 30),
        "{:?}",
        r.share_window_s
    );
    // Same request again: one recovery per request.
    let again = e.recover(&req(1));
    assert!(!again.retry);
    // Another concurrent failure (another subagent) shares the switch.
    let mut other = req(2);
    other.agent_id = Some("sub".into());
    let c = e.recover(&other);
    assert!(c.retry && !c.switched, "{}", c.why);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
}

#[test]
fn a_recovery_target_is_judged_for_the_failed_model_and_the_known_ones() {
    let w = world();
    let e = engine_with_accounts(&w);
    let env = EnvId::default_env();
    let sonnet = Some("claude-sonnet-5-5");
    {
        // No session has reported a model: a sibling that is not known does not count.
        let inner = e.lock();
        let m = e.recovery_models(&inner, &env, sonnet);
        assert_eq!(m.list(), &["claude-sonnet-5-5"]);
        assert!(!m.unknown());
        assert!(e.env_models(&inner, &env).unknown());
        // The failed request's own model not known: every window counts.
        assert!(e.recovery_models(&inner, &env, None).unknown());
    }
    // A known sibling model counts (the switch moves it too).
    Engine::note_model(&mut e.lock(), SID, None, "claude-opus-5-5");
    let inner = e.lock();
    let m = e.recovery_models(&inner, &env, sonnet);
    assert_eq!(m.list(), &["claude-opus-5-5", "claude-sonnet-5-5"]);
    assert!(!m.unknown());
}

#[test]
fn a_subagents_model_stops_counting_after_a_while() {
    let w = world();
    let e = engine_with_accounts(&w);
    let env = EnvId::default_env();
    {
        let mut inner = e.lock();
        Engine::note_model(&mut inner, SID, None, "claude-sonnet-5-5");
        Engine::note_model(&mut inner, SID, Some("agent-1"), "claude-opus-5-5");
        // The subagent's last request was long ago.
        let old = qf_engine::core::THREAD_MODEL_KEEP_MS + 1_000;
        inner.session_model.get_mut(SID).unwrap().get_mut("agent-1").unwrap().1 -= old;
    }
    let inner = e.lock();
    assert_eq!(e.env_models(&inner, &env).list(), &["claude-sonnet-5-5"]);
    drop(inner);
    // After a restart during a long subagent run, only the subagent reports: the main thread's
    // model is not known, so every window counts.
    let e = restart(&w, e);
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        agent_id: Some("agent-2".into()),
        model: Some("claude-sonnet-5-5".into()),
        ..Default::default()
    });
    let inner = e.lock();
    let m = e.env_models(&inner, &env);
    assert!(m.unknown());
    assert_eq!(m.list(), &["claude-sonnet-5-5"]);
}

#[test]
fn recovery_refuses_unconfirmed_limits_and_suggest_mode_only_records() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "suggest");
    set_obs(&e, "uuid-personal", 10.0, None);
    // Generic error: not a usage limit.
    let r = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(1),
        rate_limits: vec![SessionRateLimit {
            kind: Some("five_hour".into()),
            percent_used: Some(40.0),
            resets_at: None,
        }],
        ..Default::default()
    });
    assert!(!r.retry && !r.switched && r.why.contains("not a confirmed"));
    // Suggest mode: confirmed limit records a suggestion, no switch (headless never prompts).
    let r = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(2),
        simulated: true,
        ..Default::default()
    });
    assert!(!r.switched && r.why.contains("Suggest"));
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
    assert!(e.state_view(None, None).envs[0].suggestion.is_some());
    // The journal tells the two apart: `quayflow last` reports only the confirmed one.
    let journal = qf_engine::journal::Journal::new(w.dd.journal()).read_all();
    let decisions: Vec<bool> = journal
        .iter()
        .filter(|v| v["event"] == "recovery.decision")
        .map(|v| v["notLimit"] == true)
        .collect();
    assert_eq!(decisions, vec![true, false]);
    // The live account changes before the suggestion is accepted: it was made for the old
    // one, so accepting it switches nothing.
    {
        let mut inner = e.lock();
        let st = inner.envs.get_mut(&EnvId::default_env()).unwrap();
        st.suggestion.as_mut().unwrap().from = Some(id("uuid-elsewhere"));
    }
    let err = qf_engine::http::route(&e, "POST", "/v1/accept", "", &json!({})).unwrap_err();
    assert!(err.message.contains("live account changed"), "{}", err.message);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
}

#[test]
fn all_exhausted_switches_to_soonest_without_retry() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    set_obs(&e, "uuid-org", 100.0, Some(5 * 3_600_000));
    set_obs(&e, "uuid-personal", 100.0, Some(3_600_000));
    let r = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(1),
        simulated: true,
        ..Default::default()
    });
    assert!(r.switched && !r.retry, "{}", r.why);
    assert!(r.why.contains("soonest"));
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    // A concurrent failure is not retried on that account either: it is at its limit too.
    let c = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(2),
        agent_id: Some("sub".into()),
        simulated: true,
        ..Default::default()
    });
    assert!(!c.retry && !c.switched, "{}", c.why);
    assert!(c.why.contains("at its limit too"), "{}", c.why);
}

#[test]
fn another_sessions_model_does_not_cost_a_recovery_its_retry() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    let h = 3_600_000;
    // The main thread ran Opus earlier; a subagent on Sonnet hits the five-hour limit.
    Engine::note_model(&mut e.lock(), SID, None, "claude-opus-5-5");
    set_windows(
        &e,
        "uuid-org",
        &[("5h", 100.0, Some(5 * h)), ("7d", 30.0, Some(100 * h))],
    );
    // personal has room for Sonnet; its Opus week is used up (it resets in an hour).
    set_windows(
        &e,
        "uuid-personal",
        &[
            ("5h", 10.0, Some(4 * h)),
            ("7d", 20.0, Some(100 * h)),
            ("7d:Opus", 100.0, Some(h)),
        ],
    );
    let r = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(1),
        agent_id: Some("sub".into()),
        model: Some("claude-sonnet-5-5".into()),
        rate_limits: vec![SessionRateLimit {
            kind: Some("five_hour".into()),
            percent_used: Some(100.0),
            resets_at: None,
        }],
        ..Default::default()
    });
    assert!(r.switched && r.retry, "{}", r.why);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
}

#[test]
fn model_not_found_after_switch_switches_back() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-personal"),
        SwitchHow::Automatic,
        "test",
        false,
        true,
    )
    .unwrap();
    let r = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(1),
        model: Some("claude-opus-5-5".into()),
        error_kind: Some("model_not_found".into()),
        ..Default::default()
    });
    assert!(r.switched && r.retry, "{}", r.why);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
    let inner = e.lock();
    assert!(inner
        .config
        .account(&id("uuid-personal"))
        .unwrap()
        .unavailable_models
        .contains(&"claude-opus-5-5".to_string()));
}

#[test]
fn unknown_login_pauses_and_manual_switch_backs_it_up() {
    let w = world();
    let e = engine_with_accounts(&w);
    login_files(&w.env, "uuid-stranger", "S1", "pro");
    e.watch();
    e.tick();
    let st = e.state_view(None, None);
    assert!(st.envs[0].notices.iter().any(|n| n.kind == "unknown_login"));
    assert!(st.envs[0].automation_paused);
    set_mode(&e, "automatic");
    let r = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(1),
        simulated: true,
        ..Default::default()
    });
    assert!(!r.switched && r.why.contains("paused"));
    // Ignore keeps automation paused (B1).
    e.ignore_unknown(&EnvId::default_env()).unwrap();
    assert!(e.state_view(None, None).envs[0].automation_paused);
    // Manual switch works and keeps a protected backup of the unknown login.
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-org"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap();
    assert!(t.state.written());
    let backups: Vec<_> = std::fs::read_dir(w.dd.backups()).unwrap().flatten().collect();
    assert_eq!(backups.len(), 1);
    assert!(!std::fs::read_to_string(backups[0].path()).unwrap().contains("sk-ant"));
    assert!(!e.state_view(None, None).envs[0].automation_paused);
}

#[test]
fn repeated_external_changes_flag_another_switcher() {
    let w = world();
    let e = engine_with_accounts(&w);
    let bump = || std::thread::sleep(std::time::Duration::from_millis(30));
    login_files(&w.env, "uuid-personal", "P2", "max");
    bump();
    e.watch();
    login_files(&w.env, "uuid-org", "O2", "team");
    bump();
    e.watch();
    let st = e.state_view(None, None);
    assert!(st.envs[0].notices.iter().any(|n| n.kind == "other_switcher"));
}

#[test]
fn native_refresh_is_captured_into_the_vault() {
    let w = world();
    let e = engine_with_accounts(&w);
    login_files(&w.env, "uuid-org", "O-REFRESHED", "team");
    std::thread::sleep(std::time::Duration::from_millis(30));
    e.watch();
    let v = qf_vault::Vault::new(w.dd.vault());
    assert_eq!(
        v.load(id("uuid-org").as_str()).unwrap().refresh_token(),
        Some("sk-ant-ort-O-REFRESHED")
    );
    assert!(!e.lock().envs[&EnvId::default_env()].other_switcher);
}

#[test]
fn group_conflict_names_the_blocking_session() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.group_op("create", &json!({"name": "Work"})).unwrap();
    e.group_members("Work", &["org".into()], &[], false).unwrap();
    e.project_op("assign", "C:\\proj", Some("Work")).unwrap();
    e.tick();
    let r = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap_err();
    assert_eq!(r.code, "conflict");
    assert!(
        r.message.contains("Work") && r.message.contains("lane"),
        "{}",
        r.message
    );
    assert_eq!(r.blocked_by.unwrap().session_id, SID);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"), "refused before any write");
}

#[test]
fn proactive_suggest_then_accept_without_pin() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "suggest");
    set_obs(&e, "uuid-org", 90.0, None);
    set_obs(&e, "uuid-personal", 20.0, None);
    e.decide(&EnvId::default_env());
    let st = e.state_view(None, None);
    let sug = st.envs[0].suggestion.clone().expect("suggestion");
    assert_eq!(sug.to, id("uuid-personal"));
    assert_eq!(
        live(&w.env).as_deref(),
        Some("uuid-org"),
        "suggest never switches by itself"
    );
    let v = qf_engine::http::route(&e, "POST", "/v1/accept", "", &json!({})).unwrap();
    assert_eq!(v["ok"], true);
    for _ in 0..50 {
        if live(&w.env).as_deref() == Some("uuid-personal") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(e.state_view(None, None).envs[0].pin.is_none(), "accepting does not pin");
}

#[test]
fn crash_reconciliation_never_replays() {
    let w = world();
    let e = engine_with_accounts(&w);
    let org = id("uuid-org");
    let personal = id("uuid-personal");
    drop(e);
    // A transition that was requested and applying when the engine died; the write happened.
    let j = qf_engine::journal::Journal::new(w.dd.journal());
    j.append(
        "transition.requested",
        json!({"id": "dead1", "env": "default", "from": org, "to": personal, "how": "automatic"}),
        &[],
        true,
    )
    .unwrap();
    j.append(
        "transition.applying",
        json!({"id": "dead1", "env": "default"}),
        &[],
        true,
    )
    .unwrap();
    // One that never got to apply.
    j.append(
        "transition.requested",
        json!({"id": "dead2", "env": "default", "from": org, "to": personal, "how": "automatic"}),
        &[],
        true,
    )
    .unwrap();
    let before = live(&w.env);
    let _e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    assert_eq!(live(&w.env), before, "nothing replayed");
    let rec: Vec<_> = j
        .read_all()
        .into_iter()
        .filter(|r| r["event"] == "transition.reconciled")
        .collect();
    assert_eq!(rec.len(), 2);
    assert!(rec
        .iter()
        .any(|r| r["id"] == "dead1" && r["outcome"].as_str().unwrap().contains("did not happen")));
    assert!(rec
        .iter()
        .any(|r| r["id"] == "dead2" && r["outcome"].as_str().unwrap().contains("not started")));
    // Already reconciled: a second restart finds nothing open.
    let _e2 = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    assert_eq!(
        j.read_all()
            .iter()
            .filter(|r| r["event"] == "transition.reconciled")
            .count(),
        2
    );
}

#[test]
fn handshake_rejects_incompatible_protocol() {
    let w = world();
    let e = engine_with_accounts(&w);
    let ok = qf_engine::http::route(&e, "POST", "/v1/hello", "", &json!({"protocol": 1})).unwrap();
    assert_eq!(ok["compatible"], true);
    let bad = qf_engine::http::route(&e, "POST", "/v1/hello", "", &json!({"protocol": 7})).unwrap();
    assert_eq!(bad["compatible"], false);
    assert!(bad["message"].as_str().unwrap().contains("quayflow update"));
}

#[test]
fn journal_and_report_hold_no_secrets() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-personal"),
        SwitchHow::Manual,
        "test",
        false,
        true,
    )
    .unwrap();
    let (path, _) = e.build_report().unwrap();
    // The label "personal" must not appear as a value anywhere, except in the fixed-vocabulary
    // `kind` field whose value happens to be the same word.
    fn label_leaks(v: &serde_json::Value, key: &str) -> bool {
        match v {
            serde_json::Value::String(s) => {
                key != "kind" && s.split(|c: char| !c.is_alphanumeric()).any(|w| w == "personal")
            }
            serde_json::Value::Array(a) => a.iter().any(|x| label_leaks(x, key)),
            serde_json::Value::Object(o) => o.iter().any(|(k, x)| label_leaks(x, k)),
            _ => false,
        }
    }
    for p in [w.dd.journal(), Path::new(&path).to_path_buf()] {
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(!t.contains("sk-ant"), "secret leaked");
        let docs: Vec<serde_json::Value> = if p.extension().is_some_and(|x| x == "jsonl") {
            t.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
        } else {
            vec![serde_json::from_str(&t).unwrap()]
        };
        assert!(
            !docs.iter().any(|d| label_leaks(d, "")),
            "label leaked into a record: {}",
            p.display()
        );
    }
    let report: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        report["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "personal"),
        "the account kind is kept, not replaced by an id"
    );
    let logs: String = std::fs::read_dir(w.dd.logs())
        .unwrap()
        .flatten()
        .map(|f| std::fs::read_to_string(f.path()).unwrap())
        .collect();
    assert!(!logs.contains("sk-ant"));
}

#[test]
fn lanes_switch_independently() {
    let w = world();
    let e = engine_with_accounts(&w);
    let lane = e.lane_create("work").unwrap();
    assert!(lane.links_ok);
    // Lane check passes only when the governing version passes; seed the installed one.
    e.lane_check("work").unwrap();
    let lane_id = EnvId("work".into());
    // One login cannot be live in two environments.
    let r = e.start_switch(&lane_id, &id("uuid-org"), SwitchHow::Manual, "test", false, true);
    if let Err(r) = &r {
        assert!(
            r.message.contains("live in environment") || r.message.contains("disabled"),
            "{}",
            r.message
        );
    }
    let lane_env = qf_adapter::lanes::lane_env(&w.dd.lanes(), "work");
    assert!(qf_adapter::read_identity(&lane_env).is_none());
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
    e.lane_delete("work").unwrap();
    assert!(!lane_env.config_dir.exists());
}

/// macOS: a session started with another spelling of the lane's CLAUDE_CONFIG_DIR reads another
/// Keychain item; it is named in a notice and never counts against the Claude version.
#[cfg(target_os = "macos")]
#[test]
fn session_reading_another_keychain_item_is_flagged() {
    if std::env::var("QUAYFLOW_KEYCHAIN").is_ok_and(|v| v == "off") {
        eprintln!("Keychain turned off; skipped");
        return;
    }
    let w = world();
    let e = engine_with_accounts(&w);
    e.lane_create("work").unwrap();
    let lane_env = qf_adapter::lanes::lane_env(&w.dd.lanes(), "work");
    // Its own id: the world already runs SID in the default environment.
    const SID: &str = "22222222-3333-4444-8555-666666666666";
    session_file(&lane_env, SID, "/tmp/p", "idle");
    let dir = lane_env.config_dir.display().to_string();
    let notice = |e: &qf_engine::Shared| {
        e.tick();
        let v = e.state_view(None, None);
        v.envs
            .iter()
            .find(|x| x.id.0 == "work")
            .and_then(|x| x.notices.iter().find(|n| n.kind == "keychain_mismatch").cloned())
    };
    // The exact folder: the item Quayflow writes; nothing to say.
    qf_engine::http::route(
        &e,
        "POST",
        "/v1/hello",
        "",
        &json!({"protocol": 1, "sessionId": SID, "headless": false, "configDir": dir}),
    )
    .unwrap();
    assert!(notice(&e).is_none());
    assert!(e.keychain_mismatch(&e.lock(), SID).is_none());
    // A trailing slash names another item.
    qf_engine::http::route(
        &e,
        "POST",
        "/v1/hello",
        "",
        &json!({"protocol": 1, "sessionId": SID, "headless": false, "configDir": format!("{dir}/")}),
    )
    .unwrap();
    let n = notice(&e).expect("a notice for the stray session");
    assert!(
        n.text.contains("will not follow a switch") && n.text.contains(&dir),
        "{}",
        n.text
    );
    // A separate login store.
    qf_engine::http::route(&e, "POST", "/v1/hello", "", &json!({"protocol": 1, "sessionId": SID, "headless": false, "configDir": dir, "secureStorageDir": "/elsewhere"})).unwrap();
    assert!(notice(&e).unwrap().text.contains("CLAUDE_SECURESTORAGE_CONFIG_DIR"));
    // Its report after a switch is not adoption evidence against the version.
    let r: qf_model::api::AdoptionReport = serde_json::from_value(
        json!({"sessionId": SID, "account": "someone-else", "transition": null, "startedAt": null}),
    )
    .unwrap();
    assert!(e.adoption(&r).unwrap().starts_with("not adoption evidence"));
    assert!(e.lock().compat.get(VERSION).is_none_or(|c| c.live_pass != Some(false)));
    // A session nobody lists in a registry is never flagged.
    qf_engine::http::route(
        &e,
        "POST",
        "/v1/hello",
        "",
        &json!({"protocol": 1, "sessionId": "other", "headless": false, "configDir": "/nowhere"}),
    )
    .unwrap();
    assert!(e.keychain_mismatch(&e.lock(), "other").is_none());
    std::fs::remove_dir_all(lane_env.sessions_dir()).unwrap();
    e.tick();
    e.lane_delete("work").unwrap();
}

/// Wait (bounded) until `f` holds.
fn wait_until(what: &str, secs: u64, f: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while !f() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Run `f` on a thread; the caller waits on the receiver with a timeout, so a deadlock fails
/// the test instead of hanging it.
fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> std::sync::mpsc::Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

const BOUND: std::time::Duration = std::time::Duration::from_secs(30);

#[test]
fn lane_delete_during_an_in_flight_switch_does_not_deadlock() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.lane_create("work").unwrap();
    e.lock().config.tuning.lock_wait_s = 5;
    // Claude holds its refresh lock: the switch waits in Applying, holding the credential lock.
    std::fs::create_dir(w.env.refresh_lock()).unwrap();
    let e2 = e.clone();
    let switch = spawn(move || {
        e2.start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .map(|t| t.state)
    });
    wait_until("switch never reached Applying", 5, || {
        e.lock().envs[&EnvId::default_env()]
            .transition
            .as_ref()
            .is_some_and(|t| t.state == TransitionState::Applying)
    });
    let e3 = e.clone();
    let delete = spawn(move || e3.lane_delete("work").map_err(|x| x.message));
    std::thread::sleep(std::time::Duration::from_millis(300));
    // The engine lock stays free while the lane delete waits for the credential lock (the old
    // order held it here, and the switch then deadlocked taking it under the credential lock).
    wait_until("lane delete holds the engine lock", 5, || e.inner.try_lock().is_ok());
    std::fs::remove_dir(w.env.refresh_lock()).unwrap();
    let state = switch.recv_timeout(BOUND).expect("switch deadlocked").unwrap();
    assert_eq!(state, TransitionState::VerifyingAdoption);
    delete.recv_timeout(BOUND).expect("lane delete deadlocked").unwrap();
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    assert!(!e.lock().envs.contains_key(&EnvId("work".into())));
}

#[test]
fn lane_delete_concurrent_with_the_watcher_finishes() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.lane_create("work").unwrap();
    let (e2, env) = (e.clone(), w.env.clone());
    let watcher = spawn(move || {
        for i in 0..20 {
            login_files(&env, "uuid-org", &format!("O-W{i}"), "team");
            e2.watch();
        }
    });
    let e3 = e.clone();
    let delete = spawn(move || e3.lane_delete("work").map_err(|x| x.message));
    watcher.recv_timeout(BOUND).expect("watcher deadlocked");
    delete.recv_timeout(BOUND).expect("lane delete deadlocked").unwrap();
}

fn poc_login(dir: &Path, uuid: &str, token: &str, sub: &str) -> String {
    let env = Env::default_at(&dir.join(format!("src-{uuid}")));
    login_files(&env, uuid, token, sub);
    serde_json::to_string(&qf_adapter::read_login(&env).unwrap().unwrap()).unwrap()
}

#[test]
fn poc_migration_keeps_plaintext_until_the_import_is_saved() {
    let w = world();
    login_files(&w.env, "uuid-personal", "P1", "max");
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    e.onboarding(&json!({"credentialStorage": true, "terms": true}), true)
        .unwrap();
    e.register(None, "personal", "Default", false).unwrap();
    let poc = w._dir.path().join("poc").join("vault");
    std::fs::create_dir_all(poc.join("org")).unwrap();
    let plain = poc.join("org").join("login.json");
    std::fs::write(&plain, poc_login(w._dir.path(), "uuid-org", "O1", "team")).unwrap();
    let vault_file = w.dd.vault().join(format!("{}.{}", id("uuid-org"), qf_vault::EXT));
    // Mixing identities needs the disclosure: nothing is stored and the PoC login stays.
    let err = e.migrate_poc_from(&poc, "Default", false).unwrap_err();
    assert_eq!(err.code, "needs_disclosure");
    assert!(plain.exists(), "plaintext PoC login kept on refusal");
    assert!(!vault_file.exists(), "nothing sealed before the disclosure");
    assert!(e.lock().config.account(&id("uuid-org")).is_none());
    // An unknown group: refused, nothing touched.
    assert_eq!(e.migrate_poc_from(&poc, "Nope", true).unwrap_err().code, "not_found");
    assert!(plain.exists());
    // Accepted: sealed, saved, then the plaintext goes.
    let out = e.migrate_poc_from(&poc, "Default", true).unwrap();
    assert!(out.iter().any(|l| l.contains("imported")), "{out:?}");
    assert!(vault_file.exists());
    assert!(!plain.exists(), "plaintext removed after the import was saved");
    let saved = std::fs::read_to_string(w.dd.config()).unwrap();
    assert!(saved.contains(id("uuid-org").as_str()));
    assert!(e.lock().config.groups[0].accounts.contains(&id("uuid-org")));
}

#[test]
fn concurrent_failure_waits_for_an_in_flight_recovery_switch_and_shares_it() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    set_obs(&e, "uuid-personal", 10.0, None);
    e.lock().config.tuning.lock_wait_s = 5;
    let req = |idx: u64, agent: &str| RecoverRequest {
        session_id: SID.into(),
        turn_id: Some("t".into()),
        index: Some(idx),
        agent_id: Some(agent.into()),
        rate_limits: vec![SessionRateLimit {
            kind: Some("five_hour".into()),
            percent_used: Some(100.0),
            resets_at: None,
        }],
        ..Default::default()
    };
    std::fs::create_dir(w.env.refresh_lock()).unwrap();
    let (e1, r1) = (e.clone(), req(1, "main"));
    let first = spawn(move || e1.recover(&r1));
    wait_until("recovery switch never started", 5, || {
        e.lock().envs[&EnvId::default_env()].blocking_transition()
    });
    let (e2, r2) = (e.clone(), req(2, "sub"));
    let second = spawn(move || e2.recover(&r2));
    std::thread::sleep(std::time::Duration::from_millis(300));
    std::fs::remove_dir(w.env.refresh_lock()).unwrap();
    let a = first.recv_timeout(BOUND).unwrap();
    let b = second.recv_timeout(BOUND).unwrap();
    assert!(a.retry && a.switched, "{}", a.why);
    assert!(b.retry && !b.switched, "{}", b.why);
    assert_eq!(b.to, Some(id("uuid-personal")));
    assert_eq!(b.transition, a.transition, "one switch shared");
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
}

#[test]
fn concurrent_failure_without_limit_evidence_is_not_retried() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    set_obs(&e, "uuid-personal", 10.0, None);
    let first = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(1),
        rate_limits: vec![SessionRateLimit {
            kind: Some("five_hour".into()),
            percent_used: Some(100.0),
            resets_at: None,
        }],
        ..Default::default()
    });
    assert!(first.retry && first.switched, "{}", first.why);
    // Another failure right after, with no usage-limit evidence (and none known for the account
    // it ran on): Claude's own result stands.
    let other = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(2),
        agent_id: Some("sub".into()),
        ..Default::default()
    });
    assert!(!other.retry && !other.switched, "{}", other.why);
    assert!(other.why.contains("not a confirmed"), "{}", other.why);
    // A session view below the hard limit is no evidence either.
    let low = e.recover(&RecoverRequest {
        session_id: SID.into(),
        index: Some(3),
        agent_id: Some("sub2".into()),
        rate_limits: vec![SessionRateLimit {
            kind: Some("five_hour".into()),
            percent_used: Some(40.0),
            resets_at: None,
        }],
        ..Default::default()
    });
    assert!(!low.retry, "{}", low.why);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
}

const DEAD_SID: &str = "00000000-dead-4000-8000-000000000000";

#[test]
fn plan_check_uses_the_models_of_running_sessions_only() {
    let w = world();
    let e = engine_with_accounts(&w);
    {
        let mut inner = e.lock();
        inner
            .config
            .account_mut(&id("uuid-personal"))
            .unwrap()
            .unavailable_models
            .push("claude-opus-5-5".into());
        // A session that ended (or ran in another environment) reported that model.
        Engine::note_model(&mut inner, DEAD_SID, None, "claude-opus-5-5");
    }
    e.tick();
    assert!(
        !e.lock().session_model.contains_key(DEAD_SID),
        "ended sessions are pruned"
    );
    // A session that reported before its registry lists it counts for the default environment
    // (the cautious side) until the next tick prunes it.
    Engine::note_model(&mut e.lock(), DEAD_SID, None, "claude-opus-5-5");
    let r = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap_err();
    assert!(r.message.contains("claude-opus-5-5"), "{}", r.message);
    e.tick();
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap();
    assert!(t.state.written(), "a session not running anywhere does not decide");
    // Back, then the running session's subagent reports a model the plan cannot serve after
    // its main thread reported another: refused (each thread's latest model counts).
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-org"),
        SwitchHow::Manual,
        "test",
        false,
        true,
    )
    .unwrap();
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        model: Some("claude-sonnet-5-5".into()),
        ..Default::default()
    });
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        agent_id: Some("sub".into()),
        model: Some("claude-opus-5-5".into()),
        ..Default::default()
    });
    let switch = || {
        e.start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
    };
    let r = switch().unwrap_err();
    assert!(r.message.contains("claude-opus-5-5"), "{}", r.message);
    // `/model sonnet` in the subagent's place: its latest model replaces Opus, and the plan
    // serves the session again.
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        agent_id: Some("sub".into()),
        model: Some("claude-sonnet-5-5".into()),
        ..Default::default()
    });
    assert!(switch().unwrap().state.written());
}

#[test]
fn vault_error_clears_when_the_copy_loads_again() {
    let w = world();
    let e = engine_with_accounts(&w);
    let personal = id("uuid-personal");
    e.lock().config.account_mut(&personal).unwrap().health = Health::VaultError;
    e.tick();
    assert_eq!(e.lock().config.account(&personal).unwrap().health, Health::Ok);
    // Capturing a refresh reads the stored copy: that clears it as well.
    let org = id("uuid-org");
    e.lock().config.account_mut(&org).unwrap().health = Health::VaultError;
    login_files(&w.env, "uuid-org", "O-REFRESHED", "team");
    std::thread::sleep(std::time::Duration::from_millis(30));
    e.watch();
    assert_eq!(e.lock().config.account(&org).unwrap().health, Health::Ok);
    // A copy that really cannot be read keeps the mark.
    std::fs::write(w.dd.vault().join(format!("{personal}.{}", qf_vault::EXT)), "garbage").unwrap();
    e.lock().config.account_mut(&personal).unwrap().health = Health::VaultError;
    e.tick();
    assert_eq!(e.lock().config.account(&personal).unwrap().health, Health::VaultError);
}

#[test]
fn project_assign_to_a_missing_group_keeps_the_assignment() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.group_op("create", &json!({"name": "Work"})).unwrap();
    e.project_op("assign", "C:\\proj", Some("Work")).unwrap();
    let err = e.project_op("assign", "C:\\proj", Some("Nope")).unwrap_err();
    assert_eq!(err.code, "not_found");
    let inner = e.lock();
    assert!(inner
        .config
        .projects
        .iter()
        .any(|p| p.path == "C:\\proj" && p.group == "Work"));
}

#[test]
fn malformed_input_does_not_panic() {
    let w = world();
    let e = engine_with_accounts(&w);
    // A percent escape followed by a multi-byte character.
    qf_engine::http::route(
        &e,
        "GET",
        "/v1/state",
        "sessionId=%a\u{e9}&cwd=%\u{e9}\u{e9}",
        &json!({}),
    )
    .unwrap();
    assert_eq!(qf_engine::http::percent_decode("%41%zz+"), "A%zz ");
    assert_eq!(qf_engine::http::percent_decode("%C3%A9"), "\u{e9}");
    let accents = "\u{e9}".repeat(9);
    assert_eq!(qf_engine::transition::short(&accents), "\u{e9}".repeat(8));
    assert_eq!(qf_engine::transition::short("abc"), "abc");
}

#[test]
fn long_polls_are_capped() {
    // Parallel recoveries (each up to about 40 s) and the long-polls together must leave
    // workers for other sessions' per-request routes.
    let free = qf_engine::http::HTTP_WORKERS - qf_engine::http::MAX_LONG_POLLS;
    assert!(free >= 20, "{free} workers for per-request routes");
    let w = world();
    let e = engine_with_accounts(&w);
    let seq = e.seq();
    let query = format!("since={seq}&wait=25");
    let slots: Vec<_> = (0..qf_engine::http::MAX_LONG_POLLS)
        .map(|_| qf_engine::http::LongPollSlot::take(&e).expect("slot"))
        .collect();
    assert!(qf_engine::http::LongPollSlot::take(&e).is_none());
    let t = std::time::Instant::now();
    let v = qf_engine::http::route(&e, "GET", "/v1/events", &query, &json!({})).unwrap();
    assert!(
        t.elapsed() < std::time::Duration::from_secs(2),
        "past the cap: answered at once"
    );
    assert!(v["events"].as_array().unwrap().is_empty());
    drop(slots);
    assert_eq!(e.long_polls.load(std::sync::atomic::Ordering::SeqCst), 0);
    // With a free slot, a poll waits for the next event.
    let (e2, q2) = (e.clone(), query.clone());
    let poll = spawn(move || qf_engine::http::route(&e2, "GET", "/v1/events", &q2, &json!({})).unwrap());
    std::thread::sleep(std::time::Duration::from_millis(200));
    e.unpin(&EnvId::default_env());
    let v = poll.recv_timeout(BOUND).unwrap();
    assert!(!v["events"].as_array().unwrap().is_empty());
    assert_eq!(e.long_polls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// Write only the credential file (as a half-written switch leaves it).
fn credentials_only(env: &Env, token: &str, sub: &str) {
    let creds = json!({"claudeAiOauth": {"accessToken": format!("sk-ant-oat-{token}"), "refreshToken": format!("sk-ant-ort-{token}"), "expiresAt": 9_999_999_999_999i64, "subscriptionType": sub}});
    std::fs::write(env.credentials(), creds.to_string()).unwrap();
}

fn vault_refresh(e: &Shared, uuid: &str) -> String {
    e.vault
        .load(id(uuid).as_str())
        .unwrap()
        .refresh_token()
        .unwrap()
        .to_string()
}

fn paused(e: &Shared) -> Option<String> {
    let inner = e.lock();
    inner.envs[&EnvId::default_env()].pause_reason(&inner.config)
}

#[test]
fn mixed_login_files_are_held_and_never_captured_under_the_record() {
    let w = world();
    let e = engine_with_accounts(&w);
    assert_eq!(vault_refresh(&e, "uuid-org"), "sk-ant-ort-O1");
    // Credentials are personal's while .claude.json still names org (half-written switch).
    credentials_only(&w.env, "P1", "max");
    e.watch();
    assert_eq!(vault_refresh(&e, "uuid-org"), "sk-ant-ort-O1", "org's copy untouched");
    assert!(paused(&e).unwrap().contains("inconsistent"));
    {
        let inner = e.lock();
        let st = &inner.envs[&EnvId::default_env()];
        assert_eq!(st.mixed, Some(id("uuid-personal")));
        assert!(st.live.is_none());
    }
    // Registering from inconsistent files is refused.
    assert_eq!(e.register(None, "x", "Default", false).unwrap_err().code, "refused");
    // A refresh of the mixed credentials is not stored under org either.
    credentials_only(&w.env, "P2", "max");
    e.watch();
    assert_eq!(vault_refresh(&e, "uuid-org"), "sk-ant-ort-O1");
    // A switch writes a consistent login and lifts the hold; nothing is stored under org.
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-org"),
            SwitchHow::Manual,
            "repair",
            false,
            true,
        )
        .unwrap();
    assert!(t.state.written(), "{t:?}");
    assert_eq!(vault_refresh(&e, "uuid-org"), "sk-ant-ort-O1");
    assert!(paused(&e).is_none_or(|r| !r.contains("inconsistent")));
    assert!(e.lock().envs[&EnvId::default_env()].mixed.is_none());
    let backups = std::fs::read_dir(w.dd.backups()).unwrap().count();
    assert!(backups > 0, "the unattributable refreshed credentials were backed up");
}

#[test]
fn reconcile_detects_a_half_written_switch_and_pauses() {
    let w = world();
    let e = engine_with_accounts(&w);
    let (org, personal) = (id("uuid-org"), id("uuid-personal"));
    drop(e);
    let j = qf_engine::journal::Journal::new(w.dd.journal());
    for (ev, data) in [
        (
            "transition.requested",
            json!({"id": "half", "env": "default", "from": org, "to": personal, "how": "manual"}),
        ),
        ("transition.applying", json!({"id": "half", "env": "default"})),
    ] {
        j.append(ev, data, &[], true).unwrap();
    }
    credentials_only(&w.env, "P1", "max");
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    let rec = j
        .read_all()
        .into_iter()
        .find(|r| r["event"] == "transition.reconciled")
        .unwrap();
    assert!(rec["outcome"].as_str().unwrap().contains("half-written"), "{rec}");
    assert!(paused(&e).unwrap().contains("inconsistent"));
    assert_eq!(e.lock().envs[&EnvId::default_env()].mixed, Some(personal));
    assert_eq!(vault_refresh(&e, "uuid-org"), "sk-ant-ort-O1");
}

#[test]
fn reconcile_neither_side_really_pauses_until_resumed() {
    let w = world();
    let e = engine_with_accounts(&w);
    let personal = id("uuid-personal");
    drop(e);
    let j = qf_engine::journal::Journal::new(w.dd.journal());
    for (ev, data) in [
        (
            "transition.requested",
            json!({"id": "n", "env": "default", "from": "aaaaaaaaaaaa", "to": personal, "how": "automatic"}),
        ),
        ("transition.applying", json!({"id": "n", "env": "default"})),
    ] {
        j.append(ev, data, &[], true).unwrap();
    }
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    assert!(paused(&e).unwrap().contains("interrupted switch"));
    set_mode(&e, "automatic");
    e.tick();
    assert!(e.lock().envs[&EnvId::default_env()].decision.contains("paused"));
    qf_engine::http::route(&e, "POST", "/v1/engine", "", &json!({"action": "resume"})).unwrap();
    assert!(paused(&e).is_none_or(|r| !r.contains("interrupted switch")));
}

#[test]
fn failed_capture_of_the_outgoing_login_stops_the_switch() {
    let w = world();
    let e = engine_with_accounts(&w);
    // Claude refreshed org's token; its protected copy cannot be read or replaced.
    login_files(&w.env, "uuid-org", "O2", "team");
    let path = w.dd.vault().join(format!("{}.{}", id("uuid-org"), qf_vault::EXT));
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap();
    assert_eq!(t.state, TransitionState::Failed, "{t:?}");
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
    let creds = std::fs::read_to_string(w.env.credentials()).unwrap();
    assert!(
        creds.contains("sk-ant-ort-O2"),
        "the only fresh token is still in place"
    );
}

fn in_flight_elsewhere(e: &Shared, w: &World, to: &AccountId) {
    let lane = EnvId("lane1".into());
    let mut st = qf_engine::core::EnvState::new(Env::at(lane.clone(), w.dd.root.join("lane1")));
    st.transition = Some(Transition {
        id: "t1".into(),
        env: lane.clone(),
        from: None,
        to: to.clone(),
        how: SwitchHow::Manual,
        reason: "test".into(),
        state: TransitionState::Applying,
        requested_at: 0,
        written_at: None,
        ended_at: None,
        locked_ms: None,
        detail: None,
        failure: None,
    });
    e.lock().envs.insert(lane, st);
}

#[test]
fn a_login_switching_into_another_environment_is_refused_and_not_removable() {
    let w = world();
    let e = engine_with_accounts(&w);
    in_flight_elsewhere(&e, &w, &id("uuid-personal"));
    let r = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap_err();
    assert!(r.message.contains("two environments"), "{}", r.message);
    let err = e.remove_account("personal").unwrap_err();
    assert!(err.message.contains("in progress"), "{}", err.message);
    assert!(e.lock().config.account(&id("uuid-personal")).is_some());
}

#[test]
fn remove_account_keeps_memory_and_disk_in_step() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.remove_account("personal").unwrap();
    assert!(e.lock().config.account(&id("uuid-personal")).is_none());
    let disk = qf_engine::core::load_config(&w.dd).unwrap();
    assert!(disk.account(&id("uuid-personal")).is_none());
    assert!(!e.vault.exists(id("uuid-personal").as_str()));
}

#[test]
fn mode_without_a_group_uses_the_configured_default_group() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.group_op("create", &json!({"group": "Work"})).unwrap();
    e.group_op("default", &json!({"group": "Work"})).unwrap();
    e.group_op("mode", &json!({"mode": "manual"})).unwrap();
    let inner = e.lock();
    assert_eq!(inner.config.group("Work").unwrap().mode, Mode::Manual);
    assert_eq!(inner.config.group("Default").unwrap().mode, Mode::Automatic);
}

#[test]
fn engine_instance_lock_is_exclusive_and_survives_a_crash() {
    let w = world();
    let first = qf_engine::take_instance_lock(&w.dd).unwrap().expect("first engine");
    assert!(
        qf_engine::take_instance_lock(&w.dd).unwrap().is_none(),
        "second engine refused"
    );
    // A crashed engine leaves the file behind with a PID; its handle is gone.
    drop(first);
    std::fs::write(w.dd.engine_lock(), "4000000000").unwrap();
    assert!(qf_engine::take_instance_lock(&w.dd).unwrap().is_some());
    // An empty lock file (an engine that died before writing its PID) is not a holder.
    std::fs::write(w.dd.engine_lock(), "").unwrap();
    assert!(qf_engine::take_instance_lock(&w.dd).unwrap().is_some());
}

#[test]
fn unsafe_claude_versions_never_name_a_file() {
    use qf_engine::core::safe_version_name as ok;
    assert!(ok("2.1.104") && ok("1.0.0-beta+3"));
    for bad in ["", "..", "../x", "..\\x", "1/2", "1\\2", "CON", ".1", "1..2", "1:2"] {
        assert!(!ok(bad), "{bad}");
    }
}

#[test]
fn usage_signal_wakes_watchers_without_an_activity_entry() {
    let w = world();
    let e = engine_with_accounts(&w);
    let (seq, activity) = (e.seq(), e.lock().activity.len());
    e.signal("usage");
    assert_eq!(e.seq(), seq + 1, "watchers see a new event and redraw");
    assert_eq!(
        e.lock().activity.len(),
        activity,
        "nothing is added to the activity feed"
    );
}

fn api(e: &Shared, method: &str, path: &str, query: &str, body: serde_json::Value) -> serde_json::Value {
    qf_engine::http::route(e, method, path, query, &body).unwrap()
}

#[test]
fn explain_names_candidates_threshold_and_home_state() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_obs(&e, "uuid-org", 91.0, Some(3_600_000));
    set_obs(&e, "uuid-personal", 20.0, None);
    let v = api(&e, "GET", "/v1/explain", "", json!({}));
    assert_eq!(v["threshold"], 85.0);
    assert_eq!(v["margin"], 10.0);
    assert_eq!(v["cooldownS"], 300);
    let status = |v: &serde_json::Value, uuid: &str| {
        v["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["account"] == id(uuid).0)
            .map(|c| c["status"].as_str().unwrap().to_string())
            .unwrap()
    };
    assert_eq!(status(&v, "uuid-org"), "live");
    assert_eq!(status(&v, "uuid-personal"), "eligible");
    assert_eq!(v["homeState"], "none");
    // A stale observation is unknown, never 0%.
    {
        let mut inner = e.lock();
        for o in inner
            .observations
            .iter_mut()
            .filter(|o| o.account == id("uuid-personal"))
        {
            o.ts -= 10 * 3_600_000;
        }
    }
    let v = api(&e, "GET", "/v1/explain", "", json!({}));
    assert_eq!(status(&v, "uuid-personal"), "unknown");
    // Home: the org account is Preferred; after a manual switch away it is pinned out of a return.
    e.group_op("preferred", &json!({"group": "Default", "account": "org"}))
        .unwrap();
    assert_eq!(api(&e, "GET", "/v1/explain", "", json!({}))["homeState"], "home");
    set_obs(&e, "uuid-personal", 20.0, None);
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-personal"),
        SwitchHow::Manual,
        "test",
        false,
        true,
    )
    .unwrap();
    set_obs(&e, "uuid-org", 10.0, None);
    set_obs(&e, "uuid-personal", 30.0, None);
    assert_eq!(
        api(&e, "GET", "/v1/explain", "", json!({}))["homeState"],
        "deferred_pin"
    );
    e.unpin(&EnvId::default_env());
    assert_eq!(
        api(&e, "GET", "/v1/explain", "", json!({}))["homeState"],
        "deferred_cooldown"
    );
    api(&e, "POST", "/v1/tuning", "", json!({"cooldownS": 0}));
    let v = api(&e, "GET", "/v1/explain", "", json!({}));
    assert_eq!(v["homeState"], "ready");
    assert_eq!(v["cooldownS"], 0);
    // Home judged window by window: a closing week at 90% with five-hour room is room.
    set_windows(&e, "uuid-org", &[("5h", 10.0, None), ("7d", 90.0, Some(6 * 3_600_000))]);
    assert_eq!(api(&e, "GET", "/v1/explain", "", json!({}))["homeState"], "ready");
    // The live account stays for its own closing week: the return waits, as the policy does.
    set_windows(
        &e,
        "uuid-personal",
        &[("5h", 30.0, None), ("7d", 80.0, Some(6 * 3_600_000))],
    );
    let v = api(&e, "GET", "/v1/explain", "", json!({}));
    assert_eq!(v["homeState"], "deferred_closing", "{v}");
    assert!(v["homeDetail"].as_str().unwrap().contains("week (80%)"), "{v}");
    set_obs(&e, "uuid-org", 10.0, None);
    set_obs(&e, "uuid-personal", 30.0, None);
    // The explanation changes nothing.
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
}

#[test]
fn explain_reports_all_exhausted_and_the_soonest_account() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_obs(&e, "uuid-org", 100.0, Some(7_200_000));
    set_obs(&e, "uuid-personal", 100.0, Some(1_800_000));
    let v = api(&e, "GET", "/v1/explain", "", json!({}));
    assert_eq!(v["allExhausted"], true);
    assert_eq!(v["soonest"], id("uuid-personal").0);
    let c = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["account"] == id("uuid-personal").0)
        .unwrap()
        .clone();
    assert!(c["availableAt"].as_i64().unwrap() > time::now_ms());
    assert_eq!(c["exhausted"], true);
}

#[test]
fn identity_pin_tuning_and_pause_cause() {
    let w = world();
    let e = engine_with_accounts(&w);
    let mut cfg: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&w.env.claude_json).unwrap()).unwrap();
    cfg["oauthAccount"]["emailAddress"] = json!("avery@example.test");
    cfg["oauthAccount"]["organizationName"] = json!("Harbor Studio");
    std::fs::write(&w.env.claude_json, cfg.to_string()).unwrap();
    let v = api(&e, "GET", "/v1/identity", "env=default", json!({}));
    assert_eq!(v["account"], id("uuid-org").0);
    assert_eq!(v["display"], "avery@example.test");
    assert_eq!(v["orgName"], "Harbor Studio");
    // A registered account's identity comes from its protected copy.
    let v = api(&e, "GET", "/v1/identity", "account=personal", json!({}));
    assert_eq!(v["account"], id("uuid-personal").0);
    // Pin the live account without a switch.
    api(&e, "POST", "/v1/pin", "", json!({}));
    let st = e.state_view(Some(SID), None);
    assert_eq!(st.envs[0].pin.as_ref().unwrap().account, id("uuid-org"));
    // Tuning: bounded values only.
    api(
        &e,
        "POST",
        "/v1/tuning",
        "",
        json!({"cooldownS": 120, "pinMinutes": 30}),
    );
    assert_eq!(e.lock().config.tuning.cooldown_s, 120);
    assert_eq!(e.lock().config.tuning.pin_minutes, 30);
    assert!(qf_engine::http::route(&e, "POST", "/v1/tuning", "", &json!({"pinMinutes": 1})).is_err());
    assert_eq!(e.lock().config.tuning.pin_minutes, 30);
    // What pauses automation, as a machine word: only "user" ends on resume.
    api(&e, "POST", "/v1/engine", "", json!({"action": "pause"}));
    assert_eq!(e.state_view(None, None).envs[0].paused_by.as_deref(), Some("user"));
    api(&e, "POST", "/v1/engine", "", json!({"action": "resume"}));
    assert_eq!(e.state_view(None, None).envs[0].paused_by, None);
}

#[test]
fn report_is_previewed_then_saved_exactly_as_reviewed() {
    let w = world();
    let e = engine_with_accounts(&w);
    let before = std::fs::read_dir(w.dd.reports()).map(|d| d.count()).unwrap_or(0);
    let p = api(&e, "POST", "/v1/report/preview", "", json!({}));
    assert_eq!(
        std::fs::read_dir(w.dd.reports()).map(|d| d.count()).unwrap_or(0),
        before,
        "a preview saves nothing"
    );
    assert!(!p["text"].as_str().unwrap().contains("sk-ant"));
    assert!(qf_engine::http::route(&e, "POST", "/v1/report/save", "", &json!({"id": "other"})).is_err());
    let r = api(&e, "POST", "/v1/report/save", "", json!({"id": p["id"]}));
    let saved = std::fs::read_to_string(r["path"].as_str().unwrap()).unwrap();
    assert_eq!(saved, p["text"].as_str().unwrap());
    // A preview is saved once.
    assert!(qf_engine::http::route(&e, "POST", "/v1/report/save", "", &json!({"id": p["id"]})).is_err());
}

#[test]
fn operations_and_handoff_check_describe_without_acting() {
    let w = world();
    let e = engine_with_accounts(&w);
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-personal"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .unwrap();
    let ops = api(&e, "GET", "/v1/operations", "limit=5", json!({}));
    let op = ops
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == t.id)
        .expect("the switch is listed");
    assert!(op["records"].as_array().unwrap().len() >= 2);
    assert!(!op.to_string().contains("sk-ant"));
    // The session already runs in the default environment; a lane that does not exist is named.
    let c = api(
        &e,
        "GET",
        "/v1/handoff/check",
        &format!("sessionId={SID}&toEnv=default"),
        json!({}),
    );
    assert!(c["blocked"].as_str().unwrap().contains("already runs"));
    assert_eq!(c["running"], true);
    assert!(qf_engine::http::route(
        &e,
        "GET",
        "/v1/handoff/check",
        &format!("sessionId={SID}&toEnv=nope"),
        &json!({})
    )
    .is_err());
}

#[test]
fn an_account_at_its_limit_is_named_so_and_never_suggested() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_obs(&e, "uuid-org", 90.0, None);
    set_obs(&e, "uuid-personal", 100.0, None);
    e.decide(&EnvId::default_env());
    let st = e.state_view(None, None);
    let p = st.accounts.iter().find(|a| a.id == id("uuid-personal")).unwrap();
    let el = p.eligibility.as_ref().unwrap();
    assert!(!el.eligible);
    assert!(el.reason.starts_with("at its limit"), "{}", el.reason);
    assert!(st.envs[0].suggestion.is_none(), "no switch to an exhausted account");
    set_obs(&e, "uuid-personal", 80.0, None);
    let st = e.state_view(None, None);
    let p = st.accounts.iter().find(|a| a.id == id("uuid-personal")).unwrap();
    assert!(p.eligibility.as_ref().unwrap().reason.contains("worth a switch"));
}

#[test]
fn switch_right_after_an_outside_change_is_not_refused_as_already_live() {
    let w = world();
    let e = engine_with_accounts(&w);
    // The login changes outside Quayflow; no tick has run since, so the engine still
    // records org as live.
    std::thread::sleep(std::time::Duration::from_millis(30));
    login_files(&w.env, "uuid-personal", "P1", "max");
    let t = e
        .start_switch(
            &EnvId::default_env(),
            &id("uuid-org"),
            SwitchHow::Manual,
            "test",
            false,
            true,
        )
        .expect("the switch reads the login files before refusing as already live");
    assert_eq!(t.to, id("uuid-org"));
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"));
}

#[test]
fn mixed_login_files_are_held_again_after_a_restart() {
    let w = world();
    let e = engine_with_accounts(&w);
    credentials_only(&w.env, "P1", "max");
    e.watch();
    assert!(e.lock().envs[&EnvId::default_env()].mixed.is_some());
    drop(e);
    // The engine starts again with the same inconsistent files.
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    {
        let inner = e.lock();
        let st = &inner.envs[&EnvId::default_env()];
        assert_eq!(st.mixed, Some(id("uuid-personal")));
        assert!(st.live.is_none(), "org is not shown live with personal's tokens");
    }
    assert!(paused(&e).unwrap().contains("inconsistent"));
}

// ---------------- helpers that run the engine as in production ----------------

/// Stop the engine and start a new one on the same data folder and environment, as after a
/// crash or a sign-out. Use it for any new state the engine keeps in memory.
fn restart(w: &World, e: Shared) -> Shared {
    drop(e);
    Engine::new(w.dd.clone(), w.env.clone(), true).unwrap()
}

#[test]
fn the_tick_notices_a_login_changed_outside_quayflow() {
    // Tests elsewhere call watch() by hand; production only has the tick.
    let w = world();
    let e = engine_with_accounts(&w);
    std::thread::sleep(std::time::Duration::from_millis(30));
    login_files(&w.env, "uuid-personal", "P1", "max");
    e.tick();
    assert_eq!(e.lock().envs[&EnvId::default_env()].live, Some(id("uuid-personal")));
}

#[test]
fn pins_and_modes_survive_a_restart() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-personal"),
        SwitchHow::Manual,
        "test",
        false,
        true,
    )
    .unwrap();
    let e = restart(&w, e);
    let inner = e.lock();
    assert_eq!(inner.envs[&EnvId::default_env()].live, Some(id("uuid-personal")));
    assert_eq!(inner.config.group("Default").unwrap().mode, Mode::Automatic);
}

#[test]
fn simultaneous_failures_share_one_switch_and_both_retry() {
    for round in 0..10 {
        let w = world();
        let e = engine_with_accounts(&w);
        set_mode(&e, "automatic");
        set_obs(&e, "uuid-personal", 10.0, None);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let threads: Vec<_> = ["main", "sub"]
            .into_iter()
            .map(|agent| {
                let (e, b) = (e.clone(), barrier.clone());
                std::thread::spawn(move || {
                    b.wait();
                    e.recover(&RecoverRequest {
                        session_id: SID.into(),
                        turn_id: Some("t".into()),
                        index: Some(1),
                        agent_id: Some(agent.into()),
                        rate_limits: vec![SessionRateLimit {
                            kind: Some("five_hour".into()),
                            percent_used: Some(100.0),
                            resets_at: None,
                        }],
                        ..Default::default()
                    })
                })
            })
            .collect();
        let rs: Vec<RecoverResponse> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        let switches = rs.iter().filter(|r| r.switched).count();
        assert_eq!(
            switches,
            1,
            "round {round}: {:?}",
            rs.iter().map(|r| &r.why).collect::<Vec<_>>()
        );
        assert!(
            rs.iter().all(|r| r.retry),
            "round {round}: {:?}",
            rs.iter().map(|r| &r.why).collect::<Vec<_>>()
        );
        assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    }
}

/// A reading with a 5h window and a 7d window that resets in `week_resets_in_h` hours.
fn set_week(e: &Shared, uuid: &str, five: f64, seven: f64, week_resets_in_h: i64) {
    let mut inner = e.lock();
    let now = time::now_ms();
    qf_engine::core::merge_observation(
        &mut inner.observations,
        Observation {
            account: id(uuid),
            ts: now,
            windows: vec![
                Window {
                    key: "5h".into(),
                    pct: five,
                    resets_at: Some(now + 3_600_000),
                },
                Window {
                    key: "7d".into(),
                    pct: seven,
                    resets_at: Some(now + week_resets_in_h * 3_600_000),
                },
            ],
            source: "engine".into(),
            carried_since: None,
        },
        false,
    );
}

/// Mark the environment idle for `ms`, as if nothing had run there since.
fn idle_for(e: &Shared, ms: i64) {
    e.lock().envs.get_mut(&EnvId::default_env()).unwrap().active_at = time::now_ms() - ms;
}

#[test]
fn weekly_balance_below_the_threshold_suggests_then_switches() {
    let w = world();
    let e = engine_with_accounts(&w);
    idle_for(&e, 3_600_000);
    // org (live): 30% 5h, 40% of its week left for 5 days. personal: 70% left for 2 days.
    set_mode(&e, "suggest");
    set_week(&e, "uuid-org", 30.0, 60.0, 120);
    set_week(&e, "uuid-personal", 0.0, 30.0, 48);
    e.tick();
    let st = e.state_view(None, None);
    let sug = st.envs[0].suggestion.clone().expect("a weekly balance suggestion");
    assert_eq!(sug.to, id("uuid-personal"));
    assert!(
        sug.reason
            .starts_with("weekly balance: personal has 70% of its week left"),
        "{}",
        sug.reason
    );
    assert_eq!(
        live(&w.env).as_deref(),
        Some("uuid-org"),
        "Suggest never switches by itself"
    );

    // Weekly use close together: no suggestion, and the decision says why.
    set_week(&e, "uuid-personal", 0.0, 55.0, 120);
    e.tick();
    let st = e.state_view(None, None);
    assert!(st.envs[0].suggestion.is_none());
    assert!(
        st.envs[0].decision.ends_with("weekly use is balanced"),
        "{}",
        st.envs[0].decision
    );

    // Automatic switches on it, through the same path as any proactive switch.
    set_mode(&e, "automatic");
    set_week(&e, "uuid-personal", 0.0, 30.0, 48);
    e.tick();
    // Wait for the whole switch (the write and its bookkeeping), not only the login file.
    let done = |e: &Shared| {
        let inner = e.lock();
        let st = &inner.envs[&EnvId::default_env()];
        !st.blocking_transition() && st.last_proactive.is_some()
    };
    for _ in 0..100 {
        if done(&e) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(done(&e), "the switch did not finish");
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    // The switch's own journal record carries the reason, by account id only.
    let t = std::fs::read_to_string(w.dd.journal()).unwrap();
    let rec = t
        .lines()
        .find(|l| l.contains("\"event\":\"transition.requested\"") && l.contains("weekly balance"))
        .expect("transition.requested with the weekly balance reason");
    assert!(!rec.contains("personal has"), "label in the journal: {rec}");

    // The hysteresis keeps it there, cooldown aside: org is not clearly ahead of personal.
    e.lock().envs.get_mut(&EnvId::default_env()).unwrap().last_proactive = None;
    e.tick();
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    assert!(e.state_view(None, None).envs[0]
        .decision
        .ends_with("weekly use is balanced"));
}

#[test]
fn weekly_balance_waits_for_a_busy_session_a_request_and_a_restart() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    let waits = |e: &Shared| {
        let st = e.state_view(None, None);
        assert!(
            st.envs[0]
                .decision
                .contains("weekly balance would move to personal once this environment has been idle"),
            "{}",
            st.envs[0].decision
        );
        assert_eq!(live(&w.env).as_deref(), Some("uuid-org"), "switched while in use");
    };
    let week = |e: &Shared| {
        set_week(e, "uuid-org", 30.0, 60.0, 120);
        set_week(e, "uuid-personal", 0.0, 30.0, 48);
    };
    // Just started: the engine cannot know how long it was idle, so it waits the full time.
    week(&e);
    e.tick();
    waits(&e);

    // A session seen busy at the tick resets the wait.
    idle_for(&e, 3_600_000);
    session_file(&w.env, SID, "C:\\proj", "busy");
    week(&e);
    e.tick();
    waits(&e);

    // So does a session running a command (Claude Code shows it as "shell", not "busy").
    idle_for(&e, 3_600_000);
    session_file(&w.env, SID, "C:\\proj", "shell");
    week(&e);
    e.tick();
    waits(&e);

    // A request reported by the Mod resets it too, even with the session shown idle.
    session_file(&w.env, SID, "C:\\proj", "idle");
    idle_for(&e, 3_600_000);
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        ..Default::default()
    });
    week(&e);
    e.tick();
    waits(&e);

    // After a restart the wait starts again (the idle time is in memory only).
    idle_for(&e, 3_600_000);
    let e = restart(&w, e);
    set_mode(&e, "automatic");
    week(&e);
    e.tick();
    waits(&e);

    // Idle long enough: it balances.
    idle_for(&e, 5 * 60_000 + 1_000);
    week(&e);
    e.tick();
    let done = |e: &Shared| {
        let inner = e.lock();
        let st = &inner.envs[&EnvId::default_env()];
        !st.blocking_transition() && st.last_proactive.is_some()
    };
    for _ in 0..100 {
        if done(&e) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(done(&e), "the switch did not finish");
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
}

#[test]
fn a_switch_that_waits_for_idle_waits_for_a_session_running_a_command() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.lock().config.tuning.idle_wait_s = 2;
    let switch = |e: &Shared, to: &str| {
        let t0 = std::time::Instant::now();
        e.start_switch(&EnvId::default_env(), &id(to), SwitchHow::Automatic, "test", true, true)
            .unwrap();
        t0.elapsed()
    };
    // Claude Code shows a session running a command as "shell": the write waits for it (up to
    // the idle wait), as for "busy".
    session_file(&w.env, SID, "C:\\proj", "shell");
    let waited = switch(&e, "uuid-personal");
    assert!(
        waited >= std::time::Duration::from_millis(1800),
        "wrote after {waited:?}"
    );
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    // An idle session: no wait.
    session_file(&w.env, SID, "C:\\proj", "idle");
    let waited = switch(&e, "uuid-org");
    assert!(
        waited < std::time::Duration::from_millis(1500),
        "waited {waited:?} with every session idle"
    );
}

#[test]
fn the_idle_time_survives_a_clock_set_back_and_counts_unlisted_requests_everywhere() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.lane_create("work").unwrap();
    e.tick();
    let lane = EnvId("work".into());
    let active_at = |e: &Shared, id: &EnvId| e.lock().envs[id].active_at;

    // A clock set back 3 hours leaves the last activity in the future: the next refresh counts
    // from now, so the wait is one idle period, not the whole jump.
    e.lock().envs.get_mut(&EnvId::default_env()).unwrap().active_at = time::now_ms() + 3 * 3_600_000;
    e.tick();
    assert!(active_at(&e, &EnvId::default_env()) <= time::now_ms());

    // A request from a session no environment lists may be a lane's: every environment counts it.
    for id in [EnvId::default_env(), lane.clone()] {
        e.lock().envs.get_mut(&id).unwrap().active_at = time::now_ms() - 3_600_000;
    }
    let before = time::now_ms();
    e.step(&StepReport {
        session_id: "99999999-0000-4000-8000-000000000000".into(),
        ok: true,
        ..Default::default()
    });
    assert!(active_at(&e, &EnvId::default_env()) >= before);
    assert!(active_at(&e, &lane) >= before, "an unlisted request left the lane idle");

    // A listed session's request counts only in its own environment.
    for id in [EnvId::default_env(), lane.clone()] {
        e.lock().envs.get_mut(&id).unwrap().active_at = time::now_ms() - 3_600_000;
    }
    let before = time::now_ms();
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        ..Default::default()
    });
    assert!(active_at(&e, &EnvId::default_env()) >= before);
    assert!(
        active_at(&e, &lane) < before,
        "a default-environment request marked the lane active"
    );
    e.lane_delete("work").unwrap();
}

#[test]
fn the_proactive_cooldown_survives_a_restart() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "automatic");
    e.start_switch(
        &EnvId::default_env(),
        &id("uuid-personal"),
        SwitchHow::Automatic,
        "test",
        false,
        true,
    )
    .unwrap();
    assert_eq!(live(&w.env).as_deref(), Some("uuid-personal"));
    let e = restart(&w, e);
    // org is now clearly ahead on weekly use; the switch just made still holds the cooldown.
    set_week(&e, "uuid-personal", 30.0, 60.0, 120);
    set_week(&e, "uuid-org", 0.0, 30.0, 48);
    e.tick();
    assert_eq!(
        live(&w.env).as_deref(),
        Some("uuid-personal"),
        "switched again right after a restart"
    );
    let decision = e.state_view(None, None).envs[0].decision.clone();
    assert!(
        decision.contains("weekly balance would move to org, cooldown"),
        "{decision}"
    );
}

/// A crashed switch whose write had completed holds the cooldown after the restart too; a
/// record for an environment that no longer exists checks nothing in its place; a switch time
/// ahead of the clock counts as now.
#[test]
fn restart_cooldown_edges() {
    let w = world();
    let e = engine_with_accounts(&w);
    let org = id("uuid-org");
    let personal = id("uuid-personal");
    drop(e);
    let j = qf_engine::journal::Journal::new(w.dd.journal());
    for (tid, env) in [("done1", "default"), ("gone1", "gone")] {
        j.append(
            "transition.requested",
            json!({"id": tid, "env": env, "from": org, "to": personal, "how": "automatic"}),
            &[],
            true,
        )
        .unwrap();
        j.append("transition.applying", json!({"id": tid, "env": env}), &[], true)
            .unwrap();
    }
    // The write of done1 completed before the crash: the login files are personal's.
    login_files(&w.env, "uuid-personal", "P1", "max");
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    {
        let inner = e.lock();
        let st = &inner.envs[&EnvId::default_env()];
        assert!(
            st.last_proactive.is_some(),
            "no cooldown after a completed crashed write"
        );
        assert!(st.hold.is_none(), "the gone environment's record put a hold on default");
    }
    let rec: Vec<_> = j
        .read_all()
        .into_iter()
        .filter(|r| r["event"] == "transition.reconciled")
        .collect();
    assert!(rec.iter().any(|r| r["id"] == "done1" && r["written"] == true));
    assert!(rec
        .iter()
        .any(|r| r["id"] == "gone1" && r["outcome"].as_str().unwrap().contains("no longer exists")));
    drop(e);

    // A record from a clock that was days ahead.
    let ahead = time::now_ms() + 3 * 86_400_000;
    let mut text = std::fs::read_to_string(w.dd.journal()).unwrap();
    text.push_str(
        &json!({"ts": ahead, "event": "transition.written", "env": "default", "how": "automatic"}).to_string(),
    );
    text.push('\n');
    std::fs::write(w.dd.journal(), text).unwrap();
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    let t = e.lock().envs[&EnvId::default_env()].last_proactive.unwrap();
    assert!(t <= time::now_ms(), "a switch time ahead of the clock was kept");
}

#[test]
fn a_suggestion_that_comes_back_is_told_once_and_survives_unknown_data() {
    let w = world();
    let e = engine_with_accounts(&w);
    let env = EnvId::default_env();
    let suggest_records = || {
        std::fs::read_to_string(w.dd.journal())
            .unwrap()
            .lines()
            .filter(|l| l.contains("\"event\":\"suggest\""))
            .count()
    };
    let suggestion_id = |e: &Shared| {
        e.state_view(None, None).envs[0]
            .suggestion
            .as_ref()
            .map(|s| s.id.clone())
    };
    idle_for(&e, 3_600_000);
    set_mode(&e, "suggest");
    set_week(&e, "uuid-org", 30.0, 60.0, 120);
    set_week(&e, "uuid-personal", 0.0, 30.0, 48);
    e.tick();
    let first = suggestion_id(&e).expect("a suggestion");
    assert_eq!(suggest_records(), 1);

    // Gone for a tick (weekly use close), then back: the same id, told once.
    set_week(&e, "uuid-personal", 0.0, 55.0, 120);
    e.tick();
    assert_eq!(suggestion_id(&e), None);
    set_week(&e, "uuid-personal", 0.0, 30.0, 48);
    e.tick();
    assert_eq!(suggestion_id(&e).as_deref(), Some(first.as_str()));
    assert_eq!(suggest_records(), 1, "a comeback is not recorded or announced again");

    // The live reading goes stale: the suggestion stays while usage is only unknown...
    let age = |e: &Shared, uuid: &str, ago_ms: i64| {
        let mut inner = e.lock();
        let o = inner.observations.iter_mut().find(|o| o.account == id(uuid)).unwrap();
        o.ts = time::now_ms() - ago_ms;
    };
    age(&e, "uuid-org", 10 * 60_000);
    e.tick();
    let st = e.state_view(None, None);
    assert!(
        st.envs[0].decision.contains("not deciding on unknown data"),
        "{}",
        st.envs[0].decision
    );
    assert_eq!(suggestion_id(&e).as_deref(), Some(first.as_str()));
    // ...for at most 15 minutes after it was last decided.
    {
        let mut inner = e.lock();
        let st = inner.envs.get_mut(&env).unwrap();
        st.last_suggested.as_mut().unwrap().2 -= 16 * 60_000;
        st.suggestion.as_mut().unwrap().ts -= 16 * 60_000;
    }
    e.tick();
    assert_eq!(suggestion_id(&e), None);

    // Fresh data again, more than 30 minutes after it was last shown: told again, a new id.
    e.lock().envs.get_mut(&env).unwrap().last_suggested.as_mut().unwrap().2 -= 15 * 60_000;
    set_week(&e, "uuid-org", 30.0, 60.0, 120);
    e.tick();
    let again = suggestion_id(&e).expect("a suggestion");
    assert_ne!(again, first);
    assert_eq!(suggest_records(), 2);
}

#[test]
fn an_unreadable_journal_is_logged_not_read_as_no_switches() {
    let w = world();
    let e = engine_with_accounts(&w);
    drop(e);
    // A folder where the journal file should be: reading it fails with an error that is not
    // "not found".
    let _ = std::fs::remove_file(w.dd.journal());
    std::fs::create_dir_all(w.dd.journal()).unwrap();
    let j = qf_engine::journal::Journal::new(w.dd.journal());
    assert!(j.try_read_all().is_err());
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    let logs: String = std::fs::read_dir(w.dd.logs())
        .unwrap()
        .flatten()
        .map(|f| std::fs::read_to_string(f.path()).unwrap_or_default())
        .collect();
    assert!(logs.contains("journal.unreadable"), "no warning logged");
    drop(e);
}

#[test]
fn the_state_view_gives_the_weekly_score_of_fresh_readings_only() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_week(&e, "uuid-org", 30.0, 60.0, 120);
    set_week(&e, "uuid-personal", 0.0, 30.0, 48);
    let acct = |e: &Shared, uuid: &str| {
        e.state_view(None, None)
            .accounts
            .into_iter()
            .find(|a| a.id == id(uuid))
            .unwrap()
    };
    let p = acct(&e, "uuid-personal");
    let score = p.usage.as_ref().unwrap().weekly_per_day.unwrap();
    assert!((score - 35.0).abs() < 0.1, "{score}");
    // The eligibility reason (status, "Why this account?") carries it too.
    let why = p.eligibility.unwrap().reason;
    assert!(why.ends_with("; weekly 35%/day"), "{why}");
    // A stale reading has no score.
    {
        let mut inner = e.lock();
        let o = inner
            .observations
            .iter_mut()
            .find(|o| o.account == id("uuid-personal"))
            .unwrap();
        o.ts = time::now_ms() - 2 * 3_600_000;
    }
    let p = acct(&e, "uuid-personal");
    assert!(!p.usage.as_ref().unwrap().fresh);
    assert_eq!(p.usage.unwrap().weekly_per_day, None);
}

#[test]
fn a_suggestion_kept_through_unknown_usage_still_needs_a_valid_target() {
    let w = world();
    let e = engine_with_accounts(&w);
    set_mode(&e, "suggest");
    set_week(&e, "uuid-org", 90.0, 60.0, 120);
    set_week(&e, "uuid-personal", 0.0, 30.0, 48);
    e.tick();
    assert!(e.state_view(None, None).envs[0].suggestion.is_some(), "a suggestion");
    // The live reading goes stale, and personal is now at its limit: the suggestion goes.
    set_week(&e, "uuid-personal", 100.0, 100.0, 48);
    {
        let mut inner = e.lock();
        let o = inner
            .observations
            .iter_mut()
            .find(|o| o.account == id("uuid-org"))
            .unwrap();
        o.ts = time::now_ms() - 10 * 60_000;
    }
    e.tick();
    assert!(
        e.state_view(None, None).envs[0].suggestion.is_none(),
        "kept a suggestion to an exhausted account"
    );

    // Accept refuses a suggestion other than the one shown, and a target no longer valid.
    set_week(&e, "uuid-org", 90.0, 60.0, 120);
    set_week(&e, "uuid-personal", 0.0, 30.0, 48);
    e.tick();
    let now = e.state_view(None, None).envs[0]
        .suggestion
        .clone()
        .expect("a suggestion again");
    let err = qf_engine::http::route(&e, "POST", "/v1/accept", "", &json!({"suggestionId": "not-it"})).unwrap_err();
    assert!(err.message.contains("suggestion changed"), "{}", err.message);
    set_week(&e, "uuid-personal", 100.0, 100.0, 48);
    let err = qf_engine::http::route(&e, "POST", "/v1/accept", "", &json!({"suggestionId": now.id})).unwrap_err();
    assert!(err.message.contains("no longer a switch target"), "{}", err.message);
    assert_eq!(live(&w.env).as_deref(), Some("uuid-org"), "nothing was switched");
}

#[test]
fn a_line_torn_inside_a_character_costs_that_line_only() {
    let w = world();
    let j = qf_engine::journal::Journal::new(w.dd.journal());
    j.append(
        "transition.written",
        json!({"id": "t1", "env": "default", "how": "automatic"}),
        &[],
        true,
    )
    .unwrap();
    let mut bytes = std::fs::read(w.dd.journal()).unwrap();
    bytes.extend_from_slice(b"{\"event\":\"transition.ended\",\"detail\":\"caf\xc3");
    std::fs::write(w.dd.journal(), &bytes).unwrap();
    j.append(
        "transition.written",
        json!({"id": "t2", "env": "default", "how": "automatic"}),
        &[],
        true,
    )
    .unwrap();
    let all = j.try_read_all().expect("readable despite the torn character");
    let ids: Vec<&str> = all.iter().filter_map(|r| r["id"].as_str()).collect();
    assert_eq!(ids, ["t1", "t2"]);
}

#[test]
fn a_recovered_switch_keeps_its_own_time_across_restarts() {
    let w = world();
    let e = engine_with_accounts(&w);
    let (org, personal) = (id("uuid-org"), id("uuid-personal"));
    drop(e);
    let j = qf_engine::journal::Journal::new(w.dd.journal());
    j.append(
        "transition.requested",
        json!({"id": "d1", "env": "default", "from": org, "to": personal, "how": "automatic"}),
        &[],
        true,
    )
    .unwrap();
    j.append("transition.applying", json!({"id": "d1", "env": "default"}), &[], true)
        .unwrap();
    // The switch happened two hours ago (its records say so), then the engine died.
    let mut text = std::fs::read_to_string(w.dd.journal()).unwrap();
    let two_h_ago = time::now_ms() - 2 * 3_600_000;
    text = text
        .lines()
        .map(|l| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            if v["id"] == "d1" {
                v["ts"] = json!(two_h_ago);
            }
            v.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(w.dd.journal(), text).unwrap();
    login_files(&w.env, "uuid-personal", "P1", "max");
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    assert_eq!(e.lock().envs[&EnvId::default_env()].last_proactive, Some(two_h_ago));
    drop(e);
    // A second restart: still the switch's time, not the first restart's.
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).unwrap();
    assert_eq!(e.lock().envs[&EnvId::default_env()].last_proactive, Some(two_h_ago));
}

#[test]
fn a_partial_session_reading_never_re_dates_an_old_window() {
    let now = time::now_ms();
    let acct = id("uuid-org");
    let win = |k: &str, p: f64| Window {
        key: k.into(),
        pct: p,
        resets_at: None,
    };
    let mut list = vec![Observation {
        account: acct.clone(),
        ts: now - 2 * 3_600_000,
        windows: vec![win("5h", 10.0), win("7d:Opus", 70.0)],
        source: "engine".into(),
        carried_since: None,
    }];
    let session = |p: f64, ts: i64| Observation {
        account: acct.clone(),
        ts,
        windows: vec![win("5h", p)],
        source: "session".into(),
        carried_since: None,
    };
    qf_engine::core::merge_session_observation(&mut list, session(20.0, now), 300_000);
    assert_eq!(
        list[0].windows.iter().map(|w| w.key.as_str()).collect::<Vec<_>>(),
        ["5h"]
    );
    // A recent reading's other windows are carried over.
    list[0].windows.push(win("7d", 40.0));
    list[0].ts = now - 60_000;
    qf_engine::core::merge_session_observation(&mut list, session(25.0, now), 300_000);
    assert!(list[0].windows.iter().any(|w| w.key == "7d"));
}

#[test]
fn a_chain_of_session_readings_never_keeps_an_old_window_alive() {
    // The engine read 7d:Opus once; then only sessions report (5h), every 2 minutes, each
    // less than the carry limit after the last. 7d:Opus goes once it is older than the limit.
    let now = time::now_ms();
    let acct = id("uuid-org");
    let win = |k: &str, p: f64| Window {
        key: k.into(),
        pct: p,
        resets_at: None,
    };
    let mut list = vec![Observation {
        account: acct.clone(),
        ts: now - 600_000,
        windows: vec![win("5h", 10.0), win("7d:Opus", 70.0)],
        source: "engine".into(),
        carried_since: None,
    }];
    let session = |p: f64, ts: i64| Observation {
        account: acct.clone(),
        ts,
        windows: vec![win("5h", p)],
        source: "session".into(),
        carried_since: None,
    };
    let has_opus = |l: &[Observation]| l[0].windows.iter().any(|w| w.key == "7d:Opus");
    qf_engine::core::merge_session_observation(&mut list, session(20.0, now - 480_000), 300_000);
    assert!(
        has_opus(&list),
        "2 minutes after the engine's reading, 7d:Opus is carried"
    );
    assert_eq!(list[0].carried_since, Some(now - 600_000));
    qf_engine::core::merge_session_observation(&mut list, session(21.0, now - 360_000), 300_000);
    assert!(has_opus(&list), "4 minutes after, still within the limit");
    for t in [now - 240_000, now - 120_000, now] {
        qf_engine::core::merge_session_observation(&mut list, session(22.0, t), 300_000);
        assert!(
            !has_opus(&list),
            "past the limit from when it was read, 7d:Opus is gone"
        );
    }
    assert_eq!(list[0].ts, now);
    assert_eq!(list[0].carried_since, None);
    // The engine's next full reading starts over.
    qf_engine::core::merge_observation(
        &mut list,
        Observation {
            account: acct.clone(),
            ts: now,
            windows: vec![win("5h", 22.0), win("7d:Opus", 90.0)],
            source: "engine".into(),
            carried_since: None,
        },
        false,
    );
    qf_engine::core::merge_session_observation(&mut list, session(23.0, now + 60_000), 300_000);
    assert!(has_opus(&list));
    assert_eq!(list[0].carried_since, Some(now));
}

#[test]
fn an_out_of_range_tuning_in_config_json_is_clamped_not_fatal() {
    let w = world();
    let e = engine_with_accounts(&w);
    drop(e);
    let p = w.dd.config();
    let mut cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    cfg["tuning"]["cooldownS"] = json!(7200);
    cfg["tuning"]["pinMinutes"] = json!(0);
    std::fs::write(&p, cfg.to_string()).unwrap();
    let e = Engine::new(w.dd.clone(), w.env.clone(), true).expect("the engine starts");
    let t = e.lock().config.tuning.clone();
    assert_eq!((t.cooldown_s, t.pin_minutes), (3600, 5));
}

#[test]
fn claude_renewing_the_live_login_is_recorded_and_kept_but_never_lifts_a_set_aside() {
    let w = world();
    let e = engine_with_accounts(&w);
    let org = id("uuid-org");
    let view = |e: &Shared, uuid: &str| {
        e.state_view(None, None)
            .accounts
            .into_iter()
            .find(|a| a.id == id(uuid))
            .unwrap()
    };
    // Registering a login found in Claude's files is not a sign-in and proves no renewal.
    let v = view(&e, "uuid-org");
    assert_eq!((v.signed_in_at, v.renewed_at), (None, None));
    assert!(v.registered_at > 0);
    // Switches to and from an account write its saved copy back: not a renewal.
    for to in ["uuid-personal", "uuid-org"] {
        e.start_switch(&EnvId::default_env(), &id(to), SwitchHow::Manual, "test", false, true)
            .unwrap();
        e.tick();
    }
    assert_eq!(e.lock().envs[&EnvId::default_env()].live, Some(org.clone()));
    assert_eq!(view(&e, "uuid-org").renewed_at, None, "a switch is not a renewal");
    assert_eq!(view(&e, "uuid-personal").renewed_at, None, "a switch is not a renewal");
    // Set aside (a refused sign-in); then Claude refreshes the live login.
    e.lock().config.account_mut(&org).unwrap().health = Health::RefreshRejected;
    std::thread::sleep(std::time::Duration::from_millis(30));
    login_files(&w.env, "uuid-org", "O2", "team");
    e.tick();
    let v = view(&e, "uuid-org");
    assert!(v.renewed_at.is_some(), "Claude's refresh is a renewal");
    assert_eq!(
        v.health,
        Health::RefreshRejected,
        "new tokens do not prove the service accepts the account; only a sign-in lifts a set-aside"
    );
    // The same login written again (read again, same tokens) is not a new renewal.
    let first = v.renewed_at;
    std::thread::sleep(std::time::Duration::from_millis(30));
    login_files(&w.env, "uuid-org", "O2", "team");
    e.tick();
    assert_eq!(view(&e, "uuid-org").renewed_at, first);
    // The renewal and the set-aside are both in config.json after the tick.
    let e = restart(&w, e);
    assert_eq!(view(&e, "uuid-org").renewed_at, first);
    assert_eq!(view(&e, "uuid-org").health, Health::RefreshRejected);
}

/// Every failed request is in the log, and a failure the Mod posts late says why, in a fixed
/// vocabulary: the trace that was missing when a main-thread failure went unrecovered.
#[test]
fn failed_steps_and_skipped_failures_are_logged() {
    let w = world();
    let e = engine_with_accounts(&w);
    e.step(&StepReport {
        session_id: "S1".into(),
        turn_id: Some("turn-1".into()),
        index: Some(3),
        agent_id: None,
        ok: false,
        stop_reason: None,
        model: Some("claude-opus-5-5".into()),
        rate_limits: vec![],
        started_at: Some(1),
    });
    let late = |skipped: &str| FailureShape {
        session_id: "S1".into(),
        answer_empty: true,
        agent_id: Some("adirector-1".into()),
        skipped: Some(skipped.into()),
        failed_at: Some(42),
        ..Default::default()
    };
    e.record_failure(&late("retried_locally"));
    // Anything outside the vocabulary is logged as `other`, never as sent.
    e.record_failure(&FailureShape {
        agent_id: Some("a teammate <work@example.test>".into()),
        ..late("work@example.test")
    });
    let logs: Vec<serde_json::Value> = std::fs::read_dir(w.dd.logs())
        .unwrap()
        .flatten()
        .flat_map(|f| {
            std::fs::read_to_string(f.path())
                .unwrap_or_default()
                .lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect::<Vec<_>>()
        })
        .collect();
    let failed: Vec<_> = logs.iter().filter(|l| l["event"] == "step.failed").collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["data"]["session"], "S1");
    assert_eq!(failed[0]["data"]["index"], 3);
    let shapes: Vec<_> = logs.iter().filter(|l| l["event"] == "failure.shape").collect();
    let why: Vec<_> = shapes.iter().map(|l| l["data"]["skipped"].clone()).collect();
    assert_eq!(why, vec![json!("retried_locally"), json!("other")]);
    assert_eq!(shapes[0]["data"]["agent"], "adirector-1");
    assert_eq!(shapes[1]["data"]["agent"], "other");
    assert_eq!(shapes[0]["data"]["failedAt"], 42);
    assert!(!logs.iter().any(|l| l.to_string().contains("example.test")));
}

#[test]
fn another_models_week_does_not_move_sessions_that_run_another_model() {
    let w = world();
    let e = engine_with_accounts(&w);
    idle_for(&e, 3_600_000);
    set_mode(&e, "suggest");
    let h = 3_600_000;
    // org (live): Sonnet's own week at 95%, everything else low. personal: room, no better week.
    set_windows(
        &e,
        "uuid-org",
        &[
            ("5h", 30.0, None),
            ("7d", 40.0, Some(120 * h)),
            ("7d:Sonnet", 95.0, Some(120 * h)),
        ],
    );
    set_windows(&e, "uuid-personal", &[("5h", 5.0, None), ("7d", 50.0, Some(144 * h))]);
    // The running session has not reported its model: every window counts (the cautious side).
    e.tick();
    let st = e.state_view(None, None);
    let sug = st.envs[0].suggestion.clone().expect("a threshold suggestion");
    assert_eq!(sug.to, id("uuid-personal"));
    // It runs Opus: Sonnet's week does not limit it, and nothing is suggested.
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        model: Some("claude-opus-5-5".into()),
        ..Default::default()
    });
    e.tick();
    let st = e.state_view(None, None);
    assert!(st.envs[0].suggestion.is_none(), "{:?}", st.envs[0].suggestion);
    assert!(st.envs[0].decision.contains("below 85%"), "{}", st.envs[0].decision);
    // The explanation judges with the same models: org is live at 40%, not 95%.
    let v = api(&e, "GET", "/v1/explain", "", json!({}));
    let org = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["account"] == id("uuid-org").0)
        .unwrap()
        .clone();
    assert_eq!(org["pct"], 40.0, "{org}");
    // The models are kept in memory only: after a restart every window counts again until the
    // session's next request.
    let e = restart(&w, e);
    set_mode(&e, "suggest");
    idle_for(&e, 3_600_000);
    set_windows(
        &e,
        "uuid-org",
        &[
            ("5h", 30.0, None),
            ("7d", 40.0, Some(120 * h)),
            ("7d:Sonnet", 95.0, Some(120 * h)),
        ],
    );
    set_windows(&e, "uuid-personal", &[("5h", 5.0, None), ("7d", 50.0, Some(144 * h))]);
    e.tick();
    assert!(
        e.state_view(None, None).envs[0].suggestion.is_some(),
        "unknown after a restart"
    );
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        model: Some("claude-opus-5-5".into()),
        ..Default::default()
    });
    e.tick();
    assert!(e.state_view(None, None).envs[0].suggestion.is_none());
    // `/model sonnet`: the main thread's latest model replaces the earlier one.
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        model: Some("claude-sonnet-5-5".into()),
        ..Default::default()
    });
    e.tick();
    assert!(
        e.state_view(None, None).envs[0].suggestion.is_some(),
        "Sonnet's week counts now"
    );
    // A subagent on Opus adds its model; the main thread's stays.
    e.step(&StepReport {
        session_id: SID.into(),
        ok: true,
        agent_id: Some("agent-1".into()),
        model: Some("claude-opus-5-5".into()),
        ..Default::default()
    });
    let inner = e.lock();
    let models = e.env_models(&inner, &EnvId::default_env());
    assert_eq!(models.list(), &["claude-opus-5-5", "claude-sonnet-5-5"]);
    assert!(!models.unknown());
}
