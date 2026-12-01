use super::*;
use qf_model::{AccountKind, Group, Health, Mode, Observation, Window};

const MIN: i64 = 60_000;
const NOW: i64 = 1_000_000_000_000;

fn acct(id: &str, kind: AccountKind) -> Account {
    Account {
        id: AccountId(id.into()),
        label: id.into(),
        kind,
        org: format!("org-{id}"),
        subscription: None,
        rate_limit_tier: None,
        registered_at: 0,
        signed_in_at: None,
        renewed_at: None,
        health: Health::Ok,
        unavailable_models: vec![],
        org_name: None,
    }
}

fn obs(id: &str, age_min: i64, windows: &[(&str, f64, Option<i64>)]) -> Observation {
    Observation {
        account: AccountId(id.into()),
        ts: NOW - age_min * MIN,
        windows: windows
            .iter()
            .map(|(k, p, r)| Window {
                key: (*k).into(),
                pct: *p,
                resets_at: *r,
            })
            .collect(),
        source: "engine".into(),
        carried_since: None,
    }
}

fn group(name: &str, members: &[&str]) -> Group {
    let mut g = Group::new(name);
    g.accounts = members.iter().map(|m| AccountId((*m).into())).collect();
    g
}

struct World {
    accounts: Vec<Account>,
    groups: Vec<Group>,
    obs: Vec<Observation>,
    sessions: Vec<SessionInfo>,
    managed: ManagedLogin,
    tuning: Tuning,
    live: AccountId,
    pin: Option<Pin>,
    last: Option<i64>,
    idle_ms: i64,
}

impl World {
    fn new() -> Self {
        World {
            accounts: vec![
                acct("a", AccountKind::Organization),
                acct("b", AccountKind::Personal),
                acct("c", AccountKind::Personal),
            ],
            groups: vec![group("Default", &["a", "b", "c"])],
            obs: vec![],
            sessions: vec![],
            managed: ManagedLogin::default(),
            tuning: Tuning::default(),
            live: AccountId("a".into()),
            pin: None,
            last: None,
            idle_ms: 3_600_000,
        }
    }
    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            now: NOW,
            accounts: &self.accounts,
            governing: vec![&self.groups[0]],
            sessions: &self.sessions,
            all_groups: &self.groups,
            observations: &self.obs,
            live: Some(&self.live),
            managed: &self.managed,
            tuning: &self.tuning,
            pin: self.pin.as_ref(),
            last_proactive_switch: self.last,
            models: Models::any(),
            busy_transition: false,
            idle_ms: self.idle_ms,
        }
    }
}

fn switch_to(p: &Proactive) -> Option<&str> {
    match p {
        Proactive::Switch { to, .. } => Some(to.as_str()),
        _ => None,
    }
}

#[test]
fn below_threshold_does_nothing() {
    let mut w = World::new();
    w.obs = vec![obs("a", 0, &[("5h", 50.0, None)]), obs("b", 5, &[("5h", 0.0, None)])];
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
}

#[test]
fn threshold_switches_to_lowest_fresh_with_margin() {
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("5h", 86.0, None)]),
        obs("b", 5, &[("5h", 70.0, None)]),
        obs("c", 5, &[("5h", 74.0, None), ("7d", 80.0, None)]),
    ];
    // margin 10 => candidate must be <= 75: b (70) qualifies, c binding is 7d 80 -> excluded
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn stale_is_never_zero() {
    let mut w = World::new();
    w.obs = vec![obs("a", 0, &[("5h", 90.0, None)]), obs("b", 61, &[("5h", 0.0, None)])];
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // Stale live observation: no decision at all.
    w.obs = vec![obs("a", 6, &[("5h", 99.0, None)]), obs("b", 1, &[("5h", 0.0, None)])];
    match proactive(&w.ctx()) {
        Proactive::Unknown(why) => assert!(why.contains("not deciding"), "{why}"),
        p => panic!("{p:?}"),
    }
}

#[test]
fn cooldown_blocks_proactive() {
    let mut w = World::new();
    w.obs = vec![obs("a", 0, &[("5h", 90.0, None)]), obs("b", 1, &[("5h", 0.0, None)])];
    w.last = Some(NOW - 2 * MIN);
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    w.last = Some(NOW - 6 * MIN);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn pin_holds_until_release_level() {
    let mut w = World::new();
    w.pin = Some(Pin {
        account: AccountId("a".into()),
        until: NOW + 60 * MIN,
        at: NOW,
    });
    w.obs = vec![obs("a", 0, &[("5h", 90.0, None)]), obs("b", 1, &[("5h", 0.0, None)])];
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    w.obs[0] = obs("a", 0, &[("5h", 98.0, None)]);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
    // Expired pin no longer holds.
    w.obs[0] = obs("a", 0, &[("5h", 90.0, None)]);
    w.pin = Some(Pin {
        account: AccountId("a".into()),
        until: NOW - 1,
        at: NOW - 200 * MIN,
    });
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn pin_until_is_earlier_of_period_and_reset() {
    let t = Tuning::default();
    assert_eq!(pin_until(NOW, &t, None), NOW + 120 * MIN);
    assert_eq!(pin_until(NOW, &t, Some(NOW + 30 * MIN)), NOW + 30 * MIN);
    assert_eq!(pin_until(NOW, &t, Some(NOW - 1)), NOW + 120 * MIN);
}

#[test]
fn return_home_when_preferred_has_room() {
    let mut w = World::new();
    w.groups[0].preferred = Some(AccountId("a".into()));
    w.live = AccountId("b".into());
    w.obs = vec![obs("a", 10, &[("5h", 20.0, None)]), obs("b", 0, &[("5h", 30.0, None)])];
    let p = proactive(&w.ctx());
    assert!(matches!(p, Proactive::Switch { return_home: true, .. }), "{p:?}");
    // Home not yet reset (above threshold - margin)
    w.obs[0] = obs("a", 10, &[("5h", 80.0, None)]);
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // Pinned on b: no return home.
    w.obs[0] = obs("a", 10, &[("5h", 20.0, None)]);
    w.pin = Some(Pin {
        account: AccountId("b".into()),
        until: NOW + MIN,
        at: NOW,
    });
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
}

#[test]
fn ranks_break_close_choices_only() {
    let c = |id: &str, pct: f64, rank: Rank| Candidate {
        id: AccountId(id.into()),
        pct,
        window: "5h".into(),
        rank,
        age_s: 0,
        score: None,
        closing: None,
    };
    let r = rank_candidates(vec![
        c("x", 10.0, Rank::Normal),
        c("y", 15.0, Rank::Preferred),
        c("z", 5.0, Rank::Backup),
    ]);
    assert_eq!(r[0].id.as_str(), "y");
    // A nearly exhausted preference does not defeat a clearly suitable alternative.
    let r = rank_candidates(vec![c("x", 10.0, Rank::Normal), c("y", 70.0, Rank::Preferred)]);
    assert_eq!(r[0].id.as_str(), "x");
}

#[test]
fn managed_login_and_health_exclude() {
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("5h", 90.0, None)]),
        obs("b", 1, &[("5h", 0.0, None)]),
        obs("c", 1, &[("5h", 5.0, None)]),
    ];
    w.managed = ManagedLogin {
        force_org: vec!["org-a".into(), "org-c".into()],
        ..Default::default()
    };
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("c"));
    w.accounts[2].health = Health::RefreshRejected;
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
}

#[test]
fn plan_incompatibility_excludes() {
    let mut w = World::new();
    w.obs = vec![obs("a", 0, &[("5h", 90.0, None)]), obs("b", 1, &[("5h", 0.0, None)])];
    w.accounts[1].unavailable_models = vec!["claude-opus-5-5".into()];
    let mut ctx = w.ctx();
    ctx.models = Models::one(Some("claude-opus-5-5"));
    assert_eq!(switch_to(&proactive(&ctx)), None);
    ctx.models = Models::one(Some("claude-sonnet-5-5"));
    assert_eq!(switch_to(&proactive(&ctx)), Some("b"));
}

#[test]
fn group_conflict_names_blocker() {
    let mut w = World::new();
    w.groups.push(group("Work", &["a", "c"]));
    w.sessions = vec![SessionInfo {
        pid: 42,
        session_id: "s".into(),
        env: qf_model::EnvId::default_env(),
        name: Some("work-session".into()),
        kind: None,
        status: None,
        cwd: None,
        version: None,
        group: Some("Work".into()),
    }];
    let ctx = Ctx {
        governing: vec![&w.groups[0], &w.groups[1]],
        ..w.ctx()
    };
    match ctx.permitted(&AccountId("b".into())) {
        Err(Exclusion::GroupConflict { session, group }) => {
            assert_eq!(session, "work-session");
            assert_eq!(group, "Work");
        }
        r => panic!("{r:?}"),
    }
    assert_eq!(ctx.blocker(&AccountId("b".into())).unwrap().pid, 42);
    assert!(ctx.permitted(&AccountId("c".into())).is_ok());
}

#[test]
fn effective_mode_is_most_restrictive() {
    let mut a = Group::new("A");
    a.mode = Mode::Automatic;
    let b = Group::new("B");
    assert_eq!(effective_mode(&[&a, &b]), Mode::Suggest);
    assert_eq!(effective_mode(&[&a]), Mode::Automatic);
}

#[test]
fn limit_confirmation_prefers_session_view() {
    let mut w = World::new();
    w.obs = vec![obs("a", 0, &[("5h", 50.0, None)])];
    let ctx = w.ctx();
    assert!(confirm_limit(&ctx, &[("five_hour".into(), 100.0)], false).confirmed);
    assert!(!confirm_limit(&ctx, &[("five_hour".into(), 40.0)], false).confirmed);
    // No session view: engine observation (50%) does not confirm.
    assert!(!confirm_limit(&ctx, &[], false).confirmed);
    w.obs = vec![obs("a", 1, &[("7d", 99.5, None)])];
    assert!(confirm_limit(&w.ctx(), &[], false).confirmed);
    // Stale engine observation never confirms.
    w.obs = vec![obs("a", 30, &[("7d", 100.0, None)])];
    assert!(!confirm_limit(&w.ctx(), &[], false).confirmed);
}

#[test]
fn recovery_prefers_capacity_then_soonest() {
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("5h", 100.0, Some(NOW + 300 * MIN))]),
        obs("b", 5, &[("5h", 60.0, None)]),
        obs("c", 5, &[("5h", 30.0, None)]),
    ];
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Capacity(c) => assert_eq!(c.id.as_str(), "c"),
        r => panic!("{r:?}"),
    }
    // All exhausted: soonest is the account whose exhausted windows all reset first.
    w.obs = vec![
        obs("a", 0, &[("5h", 100.0, Some(NOW + 300 * MIN))]),
        obs(
            "b",
            5,
            &[
                ("5h", 100.0, Some(NOW + 60 * MIN)),
                ("7d", 100.0, Some(NOW + 600 * MIN)),
            ],
        ),
        obs(
            "c",
            5,
            &[("5h", 100.0, Some(NOW + 120 * MIN)), ("7d", 50.0, Some(NOW + 10 * MIN))],
        ),
    ];
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Soonest { id, available_at } => {
            assert_eq!(id.as_str(), "c");
            assert_eq!(available_at, NOW + 120 * MIN);
        }
        r => panic!("{r:?}"),
    }
    // The live account resets first: no switch.
    w.obs[0] = obs("a", 0, &[("5h", 100.0, Some(NOW + 5 * MIN))]);
    assert!(matches!(recovery_target(&w.ctx()), RecoveryTarget::None(_)));
    // Unknown reset times are not ranked.
    w.obs = vec![obs("a", 0, &[("5h", 100.0, None)]), obs("b", 5, &[("5h", 100.0, None)])];
    assert!(matches!(recovery_target(&w.ctx()), RecoveryTarget::None(_)));
}

#[test]
fn per_model_window_counts_for_that_model_only() {
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("5h", 90.0, None)]),
        obs("b", 1, &[("5h", 10.0, None), ("7d:Opus", 99.0, None)]),
    ];
    let mut ctx = w.ctx();
    ctx.models = Models::one(Some("claude-opus-5-5"));
    assert_eq!(switch_to(&proactive(&ctx)), None);
    ctx.models = Models::one(Some("claude-sonnet-5-5"));
    assert_eq!(switch_to(&proactive(&ctx)), Some("b"));
}

#[test]
fn recovery_treats_the_confirmed_live_account_as_limited() {
    let mut w = World::new();
    // The live observation predates the limit (no window at the hard limit), but the limit
    // was just confirmed: an account with a known reset is the soonest.
    w.obs = vec![
        obs("a", 3, &[("5h", 40.0, Some(NOW + 300 * MIN))]),
        obs("b", 5, &[("5h", 100.0, Some(NOW + 60 * MIN))]),
    ];
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Soonest { id, available_at } => {
            assert_eq!(id.as_str(), "b");
            assert_eq!(available_at, NOW + 60 * MIN);
        }
        r => panic!("{r:?}"),
    }
    // A live reset already in the past says nothing about the limit just hit.
    w.obs[0] = obs("a", 30, &[("5h", 100.0, Some(NOW - MIN))]);
    assert!(matches!(recovery_target(&w.ctx()), RecoveryTarget::Soonest { .. }));
    // A known future reset of the live account that comes first still wins.
    w.obs[0] = obs("a", 0, &[("5h", 100.0, Some(NOW + 5 * MIN))]);
    assert!(matches!(recovery_target(&w.ctx()), RecoveryTarget::None(_)));
}

#[test]
fn recovery_soonest_ignores_other_models_windows() {
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("5h", 100.0, Some(NOW + 300 * MIN))]),
        obs(
            "b",
            5,
            &[
                ("5h", 100.0, Some(NOW + 60 * MIN)),
                ("7d:Opus", 100.0, Some(NOW + 600 * MIN)),
            ],
        ),
        obs("c", 5, &[("5h", 100.0, Some(NOW + 90 * MIN))]),
    ];
    let soonest = |ctx: &Ctx| match recovery_target(ctx) {
        RecoveryTarget::Soonest { id, available_at } => (id.0, available_at),
        r => panic!("{r:?}"),
    };
    let mut ctx = w.ctx();
    ctx.models = Models::one(Some("claude-sonnet-5-5"));
    assert_eq!(soonest(&ctx), ("b".into(), NOW + 60 * MIN));
    ctx.models = Models::one(Some("claude-opus-5-5"));
    assert_eq!(soonest(&ctx), ("c".into(), NOW + 90 * MIN));
    // Model unknown: every window counts.
    ctx.models = Models::any();
    assert_eq!(soonest(&ctx), ("c".into(), NOW + 90 * MIN));
}

#[test]
fn recovery_soonest_never_counts_a_stale_reading_as_room() {
    let mut w = World::new();
    // b's reading is two hours old (stale) and showed room; c is exhausted with a known reset.
    w.obs = vec![
        obs("a", 0, &[("5h", 100.0, Some(NOW + 300 * MIN))]),
        obs("b", 120, &[("5h", 60.0, Some(NOW + 30 * MIN))]),
        obs("c", 5, &[("5h", 100.0, Some(NOW + 90 * MIN))]),
    ];
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Soonest { id, available_at } => {
            assert_eq!(id.as_str(), "c");
            assert_eq!(available_at, NOW + 90 * MIN);
        }
        r => panic!("{r:?}"),
    }
    // With only the stale account left, nothing is known: no switch.
    w.obs.remove(2);
    assert!(matches!(recovery_target(&w.ctx()), RecoveryTarget::None(_)));
}

const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

#[test]
fn weekly_score_is_room_per_hour_with_a_floor() {
    let o = obs("a", 0, &[("7d", 40.0, Some(NOW + 2 * DAY))]);
    assert!((weekly_score(&o, NOW).unwrap() - 60.0 / 48.0).abs() < 1e-9);
    // Resets in 10 minutes: counted as 5 hours.
    let o = obs("a", 0, &[("7d", 50.0, Some(NOW + 10 * MIN))]);
    assert!((weekly_score(&o, NOW).unwrap() - 10.0).abs() < 1e-9);
    // Nothing guessed: no 7d window, no reset, a reset in the past, per-model only.
    assert_eq!(weekly_score(&obs("a", 0, &[("5h", 10.0, Some(NOW + HOUR))]), NOW), None);
    assert_eq!(weekly_score(&obs("a", 0, &[("7d", 10.0, None)]), NOW), None);
    assert_eq!(weekly_score(&obs("a", 0, &[("7d", 10.0, Some(NOW - MIN))]), NOW), None);
    assert_eq!(
        weekly_score(&obs("a", 0, &[("7d:Opus", 10.0, Some(NOW + DAY))]), NOW),
        None
    );
}

/// a is live with 40% of its week left for 5 days; b has 70% left for 2 days.
fn balanced_world() -> World {
    let mut w = World::new();
    w.groups[0].accounts.truncate(2);
    w.obs = vec![
        obs(
            "a",
            0,
            &[("5h", 30.0, Some(NOW + HOUR)), ("7d", 60.0, Some(NOW + 5 * DAY))],
        ),
        obs("b", 5, &[("5h", 0.0, None), ("7d", 30.0, Some(NOW + 2 * DAY))]),
    ];
    w
}

#[test]
fn balance_moves_to_the_week_lost_soonest_below_the_threshold() {
    let w = balanced_world();
    match proactive(&w.ctx()) {
        Proactive::Switch {
            to,
            reason,
            return_home,
        } => {
            assert_eq!(to.as_str(), "b");
            assert!(!return_home);
            assert!(
                reason.starts_with("weekly balance: b has 70% of its week left, resets in 2 d 0 h (35%/day)"),
                "{reason}"
            );
            assert!(
                reason.contains("a has 40% of its week left, resets in 5 d 0 h (8%/day)"),
                "{reason}"
            );
        }
        p => panic!("{p:?}"),
    }
}

#[test]
fn balance_needs_a_clear_difference_both_ways() {
    let mut w = balanced_world();
    // 1.2 times better: a tie.
    w.obs[1] = obs("b", 5, &[("5h", 0.0, None), ("7d", 52.0, Some(NOW + 5 * DAY))]);
    match proactive(&w.ctx()) {
        Proactive::None(why) => assert!(why.ends_with("weekly use is balanced"), "{why}"),
        p => panic!("{p:?}"),
    }
    // 1.875 times better but only 3.5%/day apart (7.5%/day against 4%/day): a tie.
    w.obs[0] = obs("a", 0, &[("5h", 30.0, None), ("7d", 84.0, Some(NOW + 4 * DAY))]);
    w.obs[1] = obs("b", 5, &[("5h", 0.0, None), ("7d", 70.0, Some(NOW + 4 * DAY))]);
    match proactive(&w.ctx()) {
        Proactive::None(why) => assert!(why.ends_with("weekly use is balanced"), "{why}"),
        p => panic!("{p:?}"),
    }
    // After a balancing switch the old account does not pull back.
    let mut w = balanced_world();
    w.live = AccountId("b".into());
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
}

#[test]
fn balance_respects_cooldown_home_and_unknown_data() {
    let mut w = balanced_world();
    w.last = Some(NOW - 2 * MIN);
    match proactive(&w.ctx()) {
        Proactive::None(why) => assert!(why.contains("weekly balance would move to b, cooldown"), "{why}"),
        p => panic!("{p:?}"),
    }
    // Home wins: a Preferred account in the group turns the balancing trigger off.
    let mut w = balanced_world();
    w.groups[0].preferred = Some(AccountId("a".into()));
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // A live account without a score never balances away.
    let mut w = balanced_world();
    w.obs[0].windows[1].resets_at = None;
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // An unscored candidate never triggers it.
    let mut w = balanced_world();
    w.obs[1].windows[1].resets_at = None;
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // A stale candidate is never room.
    let mut w = balanced_world();
    w.obs[1].ts = NOW - 61 * MIN;
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // A candidate above threshold minus margin is not a target, whatever its week.
    let mut w = balanced_world();
    w.obs[1].windows[0].pct = 80.0;
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
}

#[test]
fn balance_waits_until_the_environment_is_idle_but_a_threshold_switch_does_not() {
    let mut w = balanced_world();
    w.groups[0].mode = Mode::Automatic;
    for idle in [0, 4 * MIN, 5 * MIN - 1] {
        w.idle_ms = idle;
        match proactive(&w.ctx()) {
            Proactive::None(why) => assert!(
                why.contains("weekly balance would move to b once this environment has been idle"),
                "{why}"
            ),
            p => panic!("idle {idle}: {p:?}"),
        }
    }
    w.idle_ms = 5 * MIN;
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
    // balanceIdleS 0 balances at once.
    w.idle_ms = 0;
    w.tuning.balance_idle_s = 0;
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
    // Suggest does not wait: the person picks the moment by accepting the suggestion.
    let mut w = balanced_world();
    w.idle_ms = 0;
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
    // At the threshold the switch is due now, busy or not.
    let mut w = balanced_world();
    w.groups[0].mode = Mode::Automatic;
    w.idle_ms = 0;
    w.obs[0].windows[0].pct = 90.0;
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn threshold_switch_picks_by_weekly_score_unscored_last() {
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("5h", 90.0, None), ("7d", 50.0, Some(NOW + 3 * DAY))]),
        obs("b", 5, &[("5h", 0.0, None), ("7d", 20.0, Some(NOW + 6 * DAY))]),
        obs("c", 5, &[("5h", 10.0, None), ("7d", 40.0, Some(NOW + DAY))]),
    ];
    // b has more room, but c's week is lost sooner (60%/day against 13%/day).
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("c"));
    // An unscored account ranks after every scored one, even with less usage.
    w.obs[2] = obs("c", 5, &[("5h", 0.0, None)]);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn close_scores_are_a_tie_that_rank_decides() {
    let c = |id: &str, score: Option<f64>, pct: f64, rank: Rank| Candidate {
        id: AccountId(id.into()),
        pct,
        window: "5h".into(),
        rank,
        age_s: 0,
        score,
        closing: None,
    };
    let per_day = |d: f64| Some(d / 24.0);
    let r = rank_by_score(vec![
        c("x", per_day(30.0), 10.0, Rank::Normal),
        c("y", per_day(27.0), 10.0, Rank::Preferred),
        c("z", None, 0.0, Rank::Preferred),
        c("w", per_day(10.0), 10.0, Rank::Preferred),
    ]);
    let ids: Vec<&str> = r.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids, ["y", "x", "w", "z"]);
}

#[test]
fn a_tie_ranked_account_never_hides_one_clearly_ahead() {
    let mut w = World::new();
    w.groups[0].ranks.insert(AccountId("c".into()), Rank::Preferred);
    // live a: 18%/day. b: 30%/day, clearly ahead. c: 26%/day, ranked Preferred, in b's tie band
    // but not clearly ahead of a.
    w.obs = vec![
        obs(
            "a",
            0,
            &[("5h", 10.0, None), ("7d", 100.0 - 18.0 * 4.0, Some(NOW + 4 * DAY))],
        ),
        obs(
            "b",
            5,
            &[("5h", 0.0, None), ("7d", 100.0 - 30.0 * 2.0, Some(NOW + 2 * DAY))],
        ),
        obs(
            "c",
            5,
            &[("5h", 0.0, None), ("7d", 100.0 - 26.0 * 2.0, Some(NOW + 2 * DAY))],
        ),
    ];
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn a_score_tie_goes_to_the_account_with_more_five_hour_room() {
    let mut w = World::new();
    // At the threshold: b and c are within 5%/day; c has 74 points less five-hour usage.
    w.obs = vec![
        obs("a", 0, &[("5h", 90.0, None), ("7d", 50.0, Some(NOW + 3 * DAY))]),
        obs(
            "b",
            5,
            &[("5h", 74.0, None), ("7d", 100.0 - 30.0 * 2.0, Some(NOW + 2 * DAY))],
        ),
        obs(
            "c",
            5,
            &[("5h", 0.0, None), ("7d", 100.0 - 27.0 * 2.0, Some(NOW + 2 * DAY))],
        ),
    ];
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("c"));
    // A clearly higher score still wins over five-hour room.
    w.obs[2] = obs(
        "c",
        5,
        &[("5h", 0.0, None), ("7d", 100.0 - 10.0 * 2.0, Some(NOW + 2 * DAY))],
    );
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn recovery_picks_by_weekly_score_and_falls_back_to_any_room() {
    let mut w = World::new();
    w.obs = vec![
        obs(
            "a",
            0,
            &[("5h", 100.0, Some(NOW + HOUR)), ("7d", 50.0, Some(NOW + 3 * DAY))],
        ),
        obs("b", 5, &[("5h", 0.0, None), ("7d", 20.0, Some(NOW + 6 * DAY))]),
        obs("c", 5, &[("5h", 10.0, None), ("7d", 40.0, Some(NOW + DAY))]),
    ];
    // The same account a proactive switch would pick, so balancing does not move again.
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Capacity(c) => assert_eq!(c.id.as_str(), "c"),
        t => panic!("{t:?}"),
    }
    // No account with room to gain: any room below the hard limit, the most first.
    w.obs[1] = obs("b", 5, &[("5h", 90.0, None)]);
    w.obs[2] = obs("c", 5, &[("5h", 95.0, None), ("7d", 40.0, Some(NOW + DAY))]);
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Capacity(c) => assert_eq!(c.id.as_str(), "b"),
        t => panic!("{t:?}"),
    }
}

#[test]
fn no_target_at_its_limit_when_threshold_minus_margin_reaches_it() {
    let mut w = World::new();
    w.groups[0].threshold = 100.0;
    w.groups[0].margin = 0.0;
    w.groups[0].accounts.truncate(2);
    w.obs = vec![
        obs("a", 0, &[("5h", 50.0, None), ("7d", 50.0, Some(NOW + 5 * DAY))]),
        obs("b", 5, &[("5h", 100.0, None), ("7d", 0.0, Some(NOW + DAY))]),
    ];
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    w.obs[0] = obs(
        "a",
        0,
        &[("5h", 100.0, Some(NOW + HOUR)), ("7d", 50.0, Some(NOW + 5 * DAY))],
    );
    assert!(!matches!(recovery_target(&w.ctx()), RecoveryTarget::Capacity(_)));
}

#[test]
fn a_last_switch_in_the_future_holds_one_cooldown_at_most() {
    let mut w = balanced_world();
    w.last = Some(NOW + 3 * DAY);
    match proactive(&w.ctx()) {
        Proactive::None(why) => assert!(why.contains("cooldown 300 s"), "{why}"),
        p => panic!("{p:?}"),
    }
}

#[test]
fn unknown_readings_are_never_called_balanced() {
    let mut w = balanced_world();
    w.obs[1].ts = NOW - 61 * MIN;
    match proactive(&w.ctx()) {
        Proactive::None(why) => assert!(!why.contains("balanced"), "{why}"),
        p => panic!("{p:?}"),
    }
    let mut w = balanced_world();
    w.obs[1].windows[1].resets_at = None;
    match proactive(&w.ctx()) {
        Proactive::None(why) => assert!(!why.contains("balanced"), "{why}"),
        p => panic!("{p:?}"),
    }
}

#[test]
fn the_switch_point_is_never_above_the_hard_limit() {
    let mut w = World::new();
    w.groups[0].threshold = 100.0;
    w.groups[0].margin = 0.0;
    w.obs = vec![obs("a", 0, &[("5h", 99.5, None)]), obs("b", 1, &[("5h", 0.0, None)])];
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
    let mut w = World::new();
    w.groups[0].threshold = 95.0;
    w.tuning.hard_limit_pct = 90.0;
    w.obs = vec![obs("a", 0, &[("5h", 92.0, None)]), obs("b", 1, &[("5h", 0.0, None)])];
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn margin_zero_never_moves_to_an_account_at_the_same_level() {
    let mut w = World::new();
    w.groups[0].margin = 0.0;
    w.groups[0].accounts.truncate(2);
    w.obs = vec![obs("a", 0, &[("5h", 85.0, None)]), obs("b", 1, &[("5h", 85.0, None)])];
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    w.obs[1] = obs("b", 1, &[("5h", 84.0, None)]);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

#[test]
fn margin_zero_never_balances_or_returns_home_to_an_account_at_the_threshold() {
    // Threshold 85, margin 0. b is exactly at 85: moving there from below the threshold would
    // be moved back at the next cooldown, and so on.
    let mut w = balanced_world();
    w.groups[0].threshold = 85.0;
    w.groups[0].margin = 0.0;
    w.obs[1] = obs("b", 5, &[("5h", 85.0, Some(NOW + HOUR)), ("7d", 10.0, Some(NOW + DAY))]);
    assert_eq!(switch_to(&proactive(&w.ctx())), None, "no weekly balance to b at 85%");
    w.obs[1] = obs("b", 5, &[("5h", 84.0, Some(NOW + HOUR)), ("7d", 10.0, Some(NOW + DAY))]);
    assert_eq!(
        switch_to(&proactive(&w.ctx())),
        Some("b"),
        "below the threshold it balances"
    );
    // Return home: home b exactly at the threshold, live a below it.
    w.groups[0].preferred = Some(AccountId("b".into()));
    w.obs[1] = obs("b", 5, &[("5h", 85.0, None)]);
    w.obs[0] = obs("a", 0, &[("5h", 20.0, None)]);
    assert_eq!(switch_to(&proactive(&w.ctx())), None, "no return home to b at 85%");
    w.obs[1] = obs("b", 5, &[("5h", 84.0, None)]);
    assert!(matches!(
        proactive(&w.ctx()),
        Proactive::Switch { return_home: true, .. }
    ));
}

#[test]
fn a_reading_dated_in_the_future_is_unknown_never_room() {
    let mut w = World::new();
    w.obs = vec![obs("a", 0, &[("5h", 90.0, None)]), obs("b", -180, &[("5h", 0.0, None)])];
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    assert_eq!(
        w.ctx().fresh_binding(&AccountId("b".into())).unwrap_err(),
        Exclusion::DatedAhead
    );
    assert!(unknown_capacity(&w.ctx()).contains(&AccountId("b".into())));
    // A minute ahead is clock skew, not a changed clock.
    w.obs[1] = obs("b", -1, &[("5h", 0.0, None)]);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("b"));
}

const H: i64 = 60 * MIN;

/// The accounts of 2026-12-01: `a` (work) live near its five-hour limit; `b` (oesis_ai_1) with
/// 13% of a week that resets in 5 hours; `c` at its five-hour limit; `d` with its week used up.
fn closing_world() -> World {
    let mut w = World::new();
    w.accounts.push(acct("d", AccountKind::Organization));
    w.groups[0].accounts.push(AccountId("d".into()));
    w.groups[0].mode = Mode::Automatic;
    w.obs = vec![
        obs(
            "a",
            0,
            &[("5h", 95.0, Some(NOW + 40 * MIN)), ("7d", 40.0, Some(NOW + 139 * H))],
        ),
        obs("b", 2, &[("5h", 0.0, None), ("7d", 87.0, Some(NOW + 5 * H))]),
        obs(
            "c",
            9,
            &[("5h", 100.0, Some(NOW + 3 * H)), ("7d", 88.0, Some(NOW + 36 * H))],
        ),
        obs("d", 2, &[("5h", 0.0, None), ("7d", 100.0, Some(NOW + 112 * H))]),
    ];
    w
}

#[test]
fn the_rest_of_a_closing_week_is_used_before_it_resets() {
    let w = closing_world();
    let p = proactive(&w.ctx());
    assert_eq!(switch_to(&p), Some("b"), "{p:?}");
    let Proactive::Switch { reason, .. } = p else {
        unreachable!()
    };
    assert!(
        reason.contains("b at 0% five-hour") || reason.contains("b at 0%"),
        "{reason}"
    );
    assert!(reason.contains("resets in 5 h"), "{reason}");
    // The same account at 87% of a week that resets in 3 days is not worth a switch.
    let mut w = closing_world();
    w.obs[1] = obs("b", 2, &[("5h", 0.0, None), ("7d", 87.0, Some(NOW + 72 * H))]);
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // With less than 3% of the closing week left, it is not worth a switch either.
    let mut w = closing_world();
    w.obs[1] = obs("b", 2, &[("5h", 0.0, None), ("7d", 98.0, Some(NOW + 5 * H))]);
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
}

#[test]
fn recovery_prefers_a_closing_week_with_five_hour_room() {
    // 18:02: `c` hit its limit; `a` had 83% of its five hours used, `b` none of them.
    let mut w = closing_world();
    w.live = AccountId("c".into());
    w.obs[0] = obs(
        "a",
        2,
        &[("5h", 83.0, Some(NOW + 3 * H)), ("7d", 40.0, Some(NOW + 139 * H))],
    );
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Capacity(c) => {
            assert_eq!(c.id.as_str(), "b");
            assert_eq!(c.pct, 0.0, "ranked by its five-hour window, not the closing week");
            assert!(c.closing.is_some());
        }
        t => panic!("{t:?}"),
    }
}

#[test]
fn a_closing_week_is_used_up_to_the_hard_limit() {
    let mut w = closing_world();
    w.live = AccountId("b".into());
    w.obs[0] = obs("a", 2, &[("5h", 10.0, None), ("7d", 20.0, Some(NOW + 120 * H))]);
    w.obs[1] = obs("b", 0, &[("5h", 20.0, None), ("7d", 95.0, Some(NOW + 5 * H))]);
    // 95% of the week is above the threshold, but the week is closing: stay.
    let p = proactive(&w.ctx());
    assert_eq!(switch_to(&p), None, "{p:?}");
    let Proactive::None(why) = p else { unreachable!() };
    assert!(why.contains("is used first"), "{why}");
    // At the hard limit it is left like any account.
    w.obs[1] = obs("b", 0, &[("5h", 20.0, None), ("7d", 99.0, Some(NOW + 5 * H))]);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("a"));
    // Its five-hour window still moves it at the threshold.
    w.obs[1] = obs("b", 0, &[("5h", 90.0, Some(NOW + H)), ("7d", 95.0, Some(NOW + 5 * H))]);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("a"));
}

#[test]
fn balancing_to_a_closing_week_does_not_wait_for_idle() {
    let mut w = closing_world();
    w.obs[0] = obs("a", 0, &[("5h", 20.0, None), ("7d", 40.0, Some(NOW + 139 * H))]);
    w.idle_ms = 0;
    let p = proactive(&w.ctx());
    assert_eq!(switch_to(&p), Some("b"), "{p:?}");
    let Proactive::Switch { reason, .. } = p else {
        unreachable!()
    };
    assert!(
        reason.starts_with("weekly balance:") && reason.contains("used before it resets"),
        "{reason}"
    );
    // A week that is not closing still waits for the environment to be idle.
    w.obs[1] = obs("b", 2, &[("5h", 0.0, None), ("7d", 10.0, Some(NOW + 30 * H))]);
    let p = proactive(&w.ctx());
    assert!(
        matches!(&p, Proactive::None(why) if why.contains("once this environment has been idle")),
        "{p:?}"
    );
}

#[test]
fn return_home_waits_for_a_closing_week() {
    let mut w = World::new();
    w.groups[0].preferred = Some(AccountId("a".into()));
    w.live = AccountId("b".into());
    w.obs = vec![
        obs("a", 2, &[("5h", 0.0, None), ("7d", 10.0, Some(NOW + 100 * H))]),
        obs("b", 0, &[("5h", 10.0, None), ("7d", 90.0, Some(NOW + 5 * H))]),
    ];
    assert_eq!(switch_to(&proactive(&w.ctx())), None);
    // Once the week is not closing, home comes first again.
    w.obs[1] = obs("b", 0, &[("5h", 10.0, None), ("7d", 50.0, Some(NOW + 72 * H))]);
    assert_eq!(switch_to(&proactive(&w.ctx())), Some("a"));
}

#[test]
fn explain_names_a_closing_week() {
    let w = closing_world();
    let b = explain_all(&w.ctx())
        .into_iter()
        .find(|(id, _)| id.as_str() == "b")
        .unwrap()
        .1;
    let text = b.expect("b is eligible");
    assert!(text.contains("week closes in 5 h with 13% left"), "{text}");
}

#[test]
fn a_sliver_of_a_closing_week_ranks_by_its_fullest_window() {
    // No account has room under 75%: recovery's fallback. B has 1.5% of a closing week left,
    // C has 40% of everything; C comes first.
    let mut w = World::new();
    w.live = AccountId("a".into());
    w.obs = vec![
        obs(
            "a",
            0,
            &[("5h", 100.0, Some(NOW + H)), ("7d", 50.0, Some(NOW + 100 * H))],
        ),
        obs("b", 2, &[("5h", 0.0, None), ("7d", 98.5, Some(NOW + 4 * H))]),
        obs("c", 2, &[("5h", 80.0, None), ("7d", 60.0, Some(NOW + 100 * H))]),
    ];
    match recovery_target(&w.ctx()) {
        RecoveryTarget::Capacity(c) => {
            assert_eq!(c.id.as_str(), "c", "{c:?}");
        }
        t => panic!("{t:?}"),
    }
}

#[test]
fn a_closing_week_left_at_the_threshold_goes_home() {
    let mut w = World::new();
    w.groups[0].preferred = Some(AccountId("a".into()));
    w.live = AccountId("b".into());
    w.obs = vec![
        obs("a", 2, &[("5h", 0.0, None), ("7d", 10.0, Some(NOW + 100 * H))]),
        // Its week closes, but its five hours are at the threshold: it is left, and home is the place.
        obs("b", 0, &[("5h", 90.0, Some(NOW + H)), ("7d", 90.0, Some(NOW + 5 * H))]),
        obs("c", 2, &[("5h", 0.0, None), ("7d", 5.0, Some(NOW + 20 * H))]),
    ];
    let p = proactive(&w.ctx());
    assert!(
        matches!(&p, Proactive::Switch { to, return_home: true, .. } if to.as_str() == "a"),
        "{p:?}"
    );
}

#[test]
fn an_account_with_only_a_closing_week_is_explained_by_that_week() {
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("5h", 10.0, None)]),
        obs("b", 2, &[("7d", 90.0, Some(NOW + 10 * H))]),
    ];
    let b = explain_all(&w.ctx())
        .into_iter()
        .find(|(id, _)| id.as_str() == "b")
        .unwrap()
        .1;
    let text = b.expect("b is eligible");
    assert!(text.starts_with("90% "), "{text}");
}

#[test]
fn decisions_never_show_zero_for_an_account_with_only_a_closing_week() {
    // Live: only a week, closing, at 92%: it stays, and says 92%, never "0%".
    let mut w = World::new();
    w.obs = vec![
        obs("a", 0, &[("7d", 92.0, Some(NOW + 6 * H))]),
        obs("b", 2, &[("5h", 10.0, None)]),
    ];
    let p = proactive(&w.ctx());
    let Proactive::None(why) = &p else { panic!("{p:?}") };
    assert!(why.contains("a at 92%"), "{why}");
    assert!(closing_hold(&w.ctx()).is_some());
    // A switch to an account whose only window is a closing week names that week.
    let mut w = closing_world();
    w.obs[1] = obs("b", 2, &[("7d", 87.0, Some(NOW + 5 * H))]);
    let Proactive::Switch { to, reason, .. } = proactive(&w.ctx()) else {
        panic!()
    };
    assert_eq!(to.as_str(), "b");
    assert!(reason.contains("b at 87%"), "{reason}");
    assert!(!reason.contains("b at 0%"), "{reason}");
}

#[test]
fn a_live_week_held_for_its_rest_is_the_closing_hold() {
    let mut w = closing_world();
    // a: 5h 40%, week 90% closing in 6 h: below the trigger, it stays for the week.
    w.obs[0] = obs("a", 0, &[("5h", 40.0, Some(NOW + H)), ("7d", 90.0, Some(NOW + 6 * H))]);
    assert_eq!(closing_hold(&w.ctx()).map(|x| x.pct), Some(90.0));
    // At the trigger by its five hours it is left anyway: no hold.
    w.obs[0] = obs("a", 0, &[("5h", 90.0, Some(NOW + H)), ("7d", 90.0, Some(NOW + 6 * H))]);
    assert!(closing_hold(&w.ctx()).is_none());
}

#[test]
fn another_models_weekly_window_does_not_move_the_running_sessions() {
    // Live `a`: Sonnet's own week at 95%, everything else low. The sessions run Opus.
    let mut w = World::new();
    w.groups[0].mode = Mode::Automatic;
    w.obs = vec![
        obs(
            "a",
            0,
            &[
                ("5h", 30.0, None),
                ("7d", 40.0, Some(NOW + 100 * H)),
                ("7d:Sonnet", 95.0, Some(NOW + 100 * H)),
            ],
        ),
        // Its week is not clearly ahead (no weekly balance): only the threshold can move.
        obs("b", 2, &[("5h", 5.0, None), ("7d", 10.0, Some(NOW + 200 * H))]),
    ];
    let mut ctx = w.ctx();
    ctx.models = Models::of([Some("claude-opus-5-5")]);
    assert_eq!(
        switch_to(&proactive(&ctx)),
        None,
        "Sonnet's week does not limit Opus sessions"
    );
    // A Sonnet session in the same environment: its week counts, and the environment moves.
    ctx.models = Models::of([Some("claude-opus-5-5"), Some("claude-sonnet-5-5")]);
    assert_eq!(switch_to(&proactive(&ctx)), Some("b"));
    // Unknown models: every per-model window counts, as before.
    ctx.models = Models::any();
    assert_eq!(switch_to(&proactive(&ctx)), Some("b"));
}

#[test]
fn a_target_must_serve_every_running_model() {
    let mut w = World::new();
    w.groups[0].mode = Mode::Automatic;
    w.accounts[1].unavailable_models = vec!["claude-opus-5-5".into()];
    w.obs = vec![
        obs("a", 0, &[("5h", 90.0, None)]),
        obs("b", 2, &[("5h", 5.0, None)]),
        obs("c", 2, &[("5h", 40.0, None)]),
    ];
    let mut ctx = w.ctx();
    ctx.models = Models::of([Some("claude-sonnet-5-5")]);
    assert_eq!(switch_to(&proactive(&ctx)), Some("b"));
    // One session runs Opus, which `b`'s plan cannot serve: the switch goes to `c`.
    ctx.models = Models::of([Some("claude-sonnet-5-5"), Some("claude-opus-5-5")]);
    assert_eq!(switch_to(&proactive(&ctx)), Some("c"));
}
