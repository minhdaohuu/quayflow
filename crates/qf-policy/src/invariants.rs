//! Rule-based tests: thousands of generated situations, each decision checked against the
//! rules in CLAUDE.md ("Invariants"), not against expected values. A new decision branch is
//! covered here without anyone thinking of its corner cases. Deterministic: a failure prints
//! its seed; `QF_INVARIANT_SEED=<n>` replays that one case.

use super::*;
use qf_model::{AccountKind, Group, Health, Mode, Observation, Window};

const NOW: i64 = 1_000_000_000_000;
const MIN: i64 = 60_000;

/// xorshift64*: no dependency, same sequence on every platform.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn pick<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize].clone()
    }
}

struct World {
    accounts: Vec<Account>,
    groups: Vec<Group>,
    governing: usize,
    obs: Vec<Observation>,
    tuning: Tuning,
    live: Option<AccountId>,
    /// The running sessions' models, and whether one of them has not reported its model.
    models: Vec<&'static str>,
    unknown_model: bool,
    managed: ManagedLogin,
    last_proactive: Option<i64>,
    idle_ms: i64,
}

fn generate(seed: u64) -> World {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let n = 2 + r.below(4) as usize;
    let ids: Vec<AccountId> = (0..n).map(|i| AccountId(format!("acct{i}"))).collect();
    let accounts = ids
        .iter()
        .map(|id| Account {
            id: id.clone(),
            label: id.0.clone(),
            kind: if r.chance(50) {
                AccountKind::Personal
            } else {
                AccountKind::Organization
            },
            org: format!("org-{}", id.0),
            subscription: None,
            rate_limit_tier: None,
            registered_at: 0,
            signed_in_at: None,
            renewed_at: None,
            health: r.pick(&[
                Health::Ok,
                Health::Ok,
                Health::Ok,
                Health::StaleAccess,
                Health::RefreshRejected,
                Health::VaultError,
            ]),
            unavailable_models: if r.chance(10) {
                vec!["claude-opus-5-5".into()]
            } else {
                vec![]
            },
            org_name: None,
        })
        .collect();
    let mut groups: Vec<Group> = vec![];
    for g in 0..1 + r.below(2) {
        let mut grp = Group::new(&format!("G{g}"));
        grp.accounts = ids.iter().filter(|_| r.chance(75)).cloned().collect();
        grp.mode = r.pick(&[Mode::Manual, Mode::Suggest, Mode::Automatic]);
        grp.threshold = r.pick(&[50.0, 80.0, 85.0, 95.0, 100.0]);
        grp.margin = r.pick(&[0.0, 5.0, 10.0]);
        if r.chance(20) && !grp.accounts.is_empty() {
            grp.preferred = Some(r.pick(&grp.accounts));
        }
        groups.push(grp);
    }
    let keys = ["5h", "7d", "7d:Opus"];
    let mut obs = vec![];
    for id in &ids {
        if !r.chance(85) {
            continue;
        }
        // Ages from fresh to far past every freshness limit.
        // Ages from fresh to far past every freshness limit, and a few dated ahead of the clock.
        let ts = NOW - r.pick(&[0, 1, 4, 6, 30, 59, 61, 180, -180]) * MIN;
        let mut windows = vec![];
        for k in keys {
            if !r.chance(70) {
                continue;
            }
            // 80, 85 and 95 sit exactly on generated thresholds (margin 0 corners).
            let pct = r.pick(&[
                0.0, 20.0, 60.0, 74.0, 76.0, 80.0, 84.0, 85.0, 86.0, 95.0, 98.0, 99.0, 100.0,
            ]);
            let resets_at = match r.below(8) {
                0 => None,
                1 => Some(NOW - r.below(120) as i64 * MIN),
                2 | 3 => Some(NOW + (1 + r.below(600)) as i64 * MIN),
                // Weekly resets up to 7 days away, so weekly scores differ widely.
                _ if k.starts_with("7d") => Some(NOW + (1 + r.below(7 * 24 * 60)) as i64 * MIN),
                _ => Some(NOW + (1 + r.below(300)) as i64 * MIN),
            };
            windows.push(Window {
                key: k.into(),
                pct,
                resets_at,
            });
        }
        obs.push(Observation {
            account: id.clone(),
            ts,
            windows,
            source: "engine".into(),
            carried_since: None,
        });
    }
    let live = if r.chance(90) { Some(r.pick(&ids)) } else { None };
    // Weekly cases: every reading has a 7d window with a reset days away, and the live reading
    // is fresh, so the weekly balancing trigger is reached often.
    if r.chance(40) {
        for o in &mut obs {
            o.windows.retain(|w| w.key != "7d" && (w.key == "5h" || r.chance(50)));
            for w in o.windows.iter_mut().filter(|w| w.key == "5h") {
                w.pct = r.pick(&[0.0, 20.0, 60.0, 90.0]);
            }
            o.windows.push(Window {
                key: "7d".into(),
                pct: r.pick(&[0.0, 10.0, 30.0, 50.0, 70.0, 84.0, 90.0, 97.0]),
                resets_at: match r.below(10) {
                    0 => None,
                    // A week about to close (within a day or two), so closing weeks are common.
                    1 => Some(NOW + (1 + r.below(48 * 60)) as i64 * MIN),
                    _ => Some(NOW + (1 + r.below(7 * 24 * 60)) as i64 * MIN),
                },
            });
            if live.as_ref() == Some(&o.account) {
                o.ts = NOW;
            }
        }
    }
    World {
        accounts,
        governing: groups.len(),
        groups,
        obs,
        tuning: Tuning {
            hard_limit_pct: r.pick(&[99.0, 99.0, 90.0]),
            balance_idle_s: r.pick(&[300, 300, 0]),
            ..Tuning::default()
        },
        live,
        // Unknown (no session has reported a model), one session's model, or two sessions on
        // different models.
        models: match r.below(4) {
            0 => vec![],
            1 => vec!["claude-opus-5-5"],
            2 => vec!["claude-sonnet-5-5"],
            _ => vec!["claude-opus-5-5", "claude-sonnet-5-5"],
        },
        // A known model next to a session that has not reported one.
        unknown_model: r.chance(15),
        managed: ManagedLogin::default(),
        last_proactive: match r.below(3) {
            0 => Some(NOW - r.below(10) as i64 * MIN),
            _ => None,
        },
        idle_ms: r.pick(&[0, 4 * MIN, 5 * MIN, 6 * MIN, 60 * MIN, 60 * MIN, 60 * MIN]),
    }
}

impl World {
    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            now: NOW,
            accounts: &self.accounts,
            governing: self.groups[..self.governing].iter().collect(),
            sessions: &[],
            all_groups: &self.groups,
            observations: &self.obs,
            live: self.live.as_ref(),
            managed: &self.managed,
            tuning: &self.tuning,
            pin: None,
            last_proactive_switch: self.last_proactive,
            models: Models::of(
                self.models
                    .iter()
                    .map(|m| Some(*m))
                    .chain(self.unknown_model.then_some(None)),
            ),
            busy_transition: false,
            idle_ms: self.idle_ms,
        }
    }
}

/// A destination must be allowed by every governing group and never be the live account.
fn allowed(ctx: &Ctx, id: &AccountId) -> Result<(), String> {
    if ctx.live == Some(id) {
        return Err("chose the live account".into());
    }
    // The plan serves every running session's model (a switch moves all of them).
    if let Some(a) = ctx.account(id) {
        if let Some(m) = ctx
            .models
            .list()
            .iter()
            .find(|m| a.unavailable_models.iter().any(|u| u.eq_ignore_ascii_case(m)))
        {
            return Err(format!("its plan cannot serve {m}, which a running session uses"));
        }
    }
    ctx.permitted(id)
        .map(|_| ())
        .map_err(|e| format!("not permitted: {}", e.explain()))
}

/// "Stale is never zero": room may only be claimed from a fresh reading below the hard limit.
fn fresh_room(ctx: &Ctx, id: &AccountId) -> Result<(), String> {
    match ctx.fresh_binding(id) {
        Ok((_, w)) if w.pct < ctx.tuning.hard_limit_pct => Ok(()),
        Ok((_, w)) => Err(format!("claimed room at {:.0}%", w.pct)),
        Err(e) => Err(format!("claimed room without a fresh reading: {}", e.explain())),
    }
}

// The rules below are computed from the windows themselves, as the docs state them, and never
// through the policy's own helpers (`closing_week`, `lead_level`, `headroom`): a rule that calls
// the code it checks passes whatever that code does.

/// The windows of `o` that limit the running models.
fn applicable<'o>(ctx: &Ctx, o: &'o Observation) -> Vec<&'o Window> {
    o.windows.iter().filter(|w| ctx.models.applies(w)).collect()
}

/// The closing week, as documented: the fullest applicable weekly window ("7d", "7d:<model>"),
/// of two equally full the one resetting first, when its known reset is after now and at most
/// 24 hours away.
fn closing<'o>(ctx: &Ctx, o: &'o Observation) -> Option<&'o Window> {
    let mut weekly: Vec<&Window> = applicable(ctx, o)
        .into_iter()
        .filter(|w| w.key == "7d" || w.key.starts_with("7d:"))
        .collect();
    weekly.sort_by(|a, b| {
        b.pct
            .partial_cmp(&a.pct)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.resets_at.unwrap_or(i64::MAX).cmp(&b.resets_at.unwrap_or(i64::MAX)))
    });
    let w = *weekly.first()?;
    let r = w.resets_at?;
    (r > ctx.now && r - ctx.now <= 24 * 60 * MIN).then_some(w)
}

/// How full an account is for switching, from a fresh reading: its fullest applicable window,
/// where a closing week below the hard limit does not count (0 when nothing else is left).
fn lead(ctx: &Ctx, id: &AccountId) -> Option<f64> {
    let (o, _) = ctx.fresh_binding(id).ok()?;
    let hard = ctx.tuning.hard_limit_pct;
    let skip = closing(ctx, o).filter(|c| c.pct < hard);
    Some(
        applicable(ctx, o)
            .into_iter()
            .filter(|w| !skip.is_some_and(|c| std::ptr::eq(c, *w)))
            .map(|w| w.pct)
            .fold(0.0, f64::max),
    )
}

/// Room for a switch under `max` (never at or above the hard limit) in every applicable window,
/// from a fresh reading; a closing week may be fuller while 3% of it is left.
fn has_headroom(ctx: &Ctx, id: &AccountId, max: f64) -> bool {
    let hard = ctx.tuning.hard_limit_pct;
    let Ok((o, _)) = ctx.fresh_binding(id) else {
        return false;
    };
    let cap = max.min(hard - 0.0001);
    let week = closing(ctx, o);
    applicable(ctx, o).into_iter().all(|w| {
        let limit = if week.is_some_and(|c| std::ptr::eq(c, w)) {
            (97.0f64).min(hard - 0.0001).max(cap)
        } else {
            cap
        };
        w.pct <= limit
    })
}

/// Every applicable window of a target is below the hard limit (a fresh reading).
fn below_hard(ctx: &Ctx, id: &AccountId) -> Result<(), String> {
    let (o, _) = ctx.fresh_binding(id).map_err(|e| e.explain())?;
    match applicable(ctx, o)
        .into_iter()
        .find(|w| w.pct >= ctx.tuning.hard_limit_pct)
    {
        Some(w) => Err(format!("{} at {:.0}%, at or above the hard limit", w.key, w.pct)),
        None => Ok(()),
    }
}

fn check(seed: u64) -> Result<(), String> {
    let w = generate(seed);
    let ctx = w.ctx();
    let hard = ctx.tuning.hard_limit_pct;

    // The strictest mode among the governing groups applies.
    let strictest = ctx.governing.iter().map(|g| g.mode).min().unwrap_or_default();
    if effective_mode(&ctx.governing) != strictest {
        return Err("effective mode is not the strictest".into());
    }

    if let Proactive::Switch { to, .. } = proactive(&ctx) {
        allowed(&ctx, &to).map_err(|e| format!("proactive: {e}"))?;
        fresh_room(&ctx, &to).map_err(|e| format!("proactive: {e}"))?;
        below_hard(&ctx, &to).map_err(|e| format!("proactive target: {e}"))?;
        if ctx.live.is_none_or(|l| ctx.fresh_binding(l).is_err()) {
            return Err("proactive switch decided on unknown live usage".into());
        }
    }
    if let Some(why) = balancing_broken(&ctx) {
        return Err(format!("weekly balance: {why}"));
    }
    if let Some(why) = threshold_pick_broken(&ctx) {
        return Err(why);
    }
    // How long the environment has been idle decides only an automatic weekly balance: every
    // other decision is the same when it was busy a moment ago and when it was idle for hours.
    let busy = Ctx {
        idle_ms: 0,
        ..ctx.clone()
    };
    let idle = Ctx {
        idle_ms: 24 * 60 * MIN,
        ..ctx.clone()
    };
    let (pb, pi) = (proactive(&busy), proactive(&idle));
    let waited = matches!(&pb, Proactive::None(why) if why.contains("once this environment has been idle"));
    let balanced = matches!(&pi, Proactive::Switch { reason, .. } if reason.starts_with("weekly balance:"));
    if pb != pi && !(waited && balanced) {
        return Err(format!(
            "the idle time changed a decision other than weekly balance: {pb:?} / {pi:?}"
        ));
    }
    // The switch point is never above the hard limit, and a threshold switch never moves to an
    // account at the live account's own level (it would move back at the next cooldown).
    // Levels are lead levels: a closing week counts only at the hard limit.
    if let Some(live) = ctx.live {
        if let Some(lw) = lead(&ctx, live) {
            let trigger = effective_threshold(&ctx.governing).min(ctx.tuning.hard_limit_pct);
            let decision = proactive(&ctx);
            // A live window at or above the hard limit is never "below", whatever weeks close.
            if let Ok((o, _)) = ctx.fresh_binding(live) {
                if let Some(w) = applicable(&ctx, o).into_iter().find(|w| w.pct >= hard) {
                    if matches!(&decision, Proactive::None(why) if why.contains(", below ")) {
                        return Err(format!("live {} at {:.0}% called below: {decision:?}", w.key, w.pct));
                    }
                }
            }
            match &decision {
                Proactive::None(why) if why.contains(", below ") && lw >= trigger => {
                    return Err(format!("live at {lw:.0}% >= {trigger:.0}% called below: {why}"));
                }
                Proactive::Switch {
                    to, return_home: false, ..
                } if lw >= trigger => {
                    let tw = lead(&ctx, to).unwrap_or(f64::INFINITY);
                    if tw >= lw {
                        return Err(format!("threshold switch to {tw:.0}%, not below the live {lw:.0}%"));
                    }
                }
                // A move from below the trigger (return home, weekly balance) lands below it
                // too: a target at or above it is moved away at the next cooldown, then back.
                Proactive::Switch { to, .. } if lw < trigger => {
                    let tw = lead(&ctx, to).unwrap_or(f64::INFINITY);
                    if tw >= trigger {
                        return Err(format!(
                            "switch from {lw:.0}% below the trigger to {tw:.0}%, at or above {trigger:.0}%"
                        ));
                    }
                }
                _ => {}
            }
            // A live account in its closing week (below the hard limit) that stays is not taken home
            // before that week is used: its rest is lost at the reset, home is still there after it.
            if let Ok((o, _)) = ctx.fresh_binding(live) {
                let closing = closing_week(o, &ctx.models, ctx.now).is_some_and(|c| c.pct < ctx.tuning.hard_limit_pct);
                if closing && lw < trigger {
                    if let Proactive::Switch {
                        reason,
                        return_home: true,
                        ..
                    } = &decision
                    {
                        return Err(format!("returned home from a closing week: {reason}"));
                    }
                }
            }
            // No ping-pong: from the account switched to, with the same readings and the cooldown
            // over, the next decision never moves straight back (a return home aside).
            if let Proactive::Switch {
                to, return_home: false, ..
            } = &decision
            {
                let after = Ctx {
                    live: Some(to),
                    last_proactive_switch: None,
                    ..ctx.clone()
                };
                if let Proactive::Switch {
                    to: back,
                    return_home: false,
                    reason,
                } = proactive(&after)
                {
                    if &back == live {
                        return Err(format!("switched to {to:?} and straight back: {reason}"));
                    }
                }
            }
        }
    }

    match recovery_target(&ctx) {
        RecoveryTarget::Capacity(c) => {
            allowed(&ctx, &c.id).map_err(|e| format!("recovery: {e}"))?;
            fresh_room(&ctx, &c.id).map_err(|e| format!("recovery: {e}"))?;
            below_hard(&ctx, &c.id).map_err(|e| format!("recovery target: {e}"))?;
            // An account with room to gain, when one exists, as a proactive switch would pick:
            // below the trigger, so it is not moved away again at the next cooldown.
            let threshold = effective_threshold(&ctx.governing);
            let trigger = threshold.min(hard);
            let max = (threshold - effective_margin(&ctx.governing)).min(trigger - 0.0001);
            let gain = |id: &AccountId| has_headroom(&ctx, id, max);
            let any_gain = ctx.governing[0]
                .accounts
                .iter()
                .any(|id| allowed(&ctx, id).is_ok() && gain(id));
            if any_gain && !gain(&c.id) {
                return Err("recovery chose an account without room to gain over one with it".into());
            }
            if any_gain && lead(&ctx, &c.id).is_some_and(|l| l >= trigger) {
                return Err(format!(
                    "recovery chose an account at or above the trigger {trigger:.0}%"
                ));
            }
        }
        RecoveryTarget::Soonest { id, available_at } => {
            allowed(&ctx, &id).map_err(|e| format!("soonest: {e}"))?;
            // Availability is known only from an exhausted window with a known reset.
            let o = ctx.observation(&id).ok_or("soonest without an observation")?;
            let exhausted: Vec<&Window> = o
                .windows
                .iter()
                .filter(|x| x.pct >= hard && ctx.models.applies(x))
                .collect();
            if exhausted.is_empty() {
                return Err("soonest: no exhausted window, so availability is unknown, not now".into());
            }
            if exhausted.iter().any(|x| x.resets_at.is_none()) {
                return Err("soonest: an exhausted window has no reset time".into());
            }
            if available_at < ctx.now {
                return Err("soonest: available in the past".into());
            }
            // Never a fresh account with room: that would have been a Capacity target.
            if fresh_room(&ctx, &id).is_ok() {
                return Err("soonest chosen over a fresh account with room".into());
            }
        }
        RecoveryTarget::None(_) => {}
    }

    // Accounts a recovery polls on demand: exactly the allowed destinations with no reading or
    // a stale one, whenever no account with known room exists (Soonest and None included).
    let polled = poll_before_recovery(&ctx);
    let has_room = matches!(recovery_target(&ctx), RecoveryTarget::Capacity(_));
    if has_room && !polled.is_empty() {
        return Err("polled although an account with known room exists".into());
    }
    let unknown = |id: &AccountId| {
        ctx.observation(id)
            .is_none_or(|o| o.dated_ahead(ctx.now) || o.age_ms(ctx.now) / 1000 > ctx.fresh_limit_s(id))
    };
    for id in &polled {
        allowed(&ctx, id).map_err(|e| format!("poll_before_recovery: {e}"))?;
        if ctx.fresh_binding(id).is_ok() || !unknown(id) {
            return Err("poll_before_recovery listed an account with a fresh reading".into());
        }
    }
    if !has_room {
        for g in &ctx.governing {
            for id in &g.accounts {
                if allowed(&ctx, id).is_ok() && unknown(id) && !polled.contains(id) {
                    return Err(format!("{id:?} has unknown capacity but is not polled"));
                }
            }
        }
    }

    // The live account is read before confirming only when its usage is unknown and the
    // session sent no percentages; never with percentages, never for a fresh reading.
    if live_usage_unknown(&ctx, &[("five_hour".into(), 100.0)], false).is_some()
        || live_usage_unknown(&ctx, &[], true).is_some()
    {
        return Err("live usage read although the session sent percentages or simulated".into());
    }
    match (live_usage_unknown(&ctx, &[], false), ctx.live) {
        (Some(l), Some(live)) if &l == live && unknown(live) => {}
        (None, None) => {}
        (None, Some(live)) if !unknown(live) => {}
        (got, live) => return Err(format!("live_usage_unknown {got:?} for live {live:?}")),
    }

    // The closing week is the documented one, on every reading.
    for o in &w.obs {
        let mine = closing(&ctx, o).map(|c| (c.key.clone(), c.pct));
        let theirs = closing_week(o, &ctx.models, ctx.now).map(|c| (c.key.clone(), c.pct));
        if mine.as_ref().map(|m| m.1) != theirs.as_ref().map(|t| t.1) {
            return Err(format!("closing week {theirs:?}, documented {mine:?}"));
        }
    }

    for (id, r) in explain_all(&ctx) {
        if r.is_ok() {
            allowed(&ctx, &id).map_err(|e| format!("explain_all: {e}"))?;
            fresh_room(&ctx, &id).map_err(|e| format!("explain_all eligible: {e}"))?;
        }
    }
    Ok(())
}

/// A switch below the threshold that is not a return home is a weekly balancing switch:
/// cooldown over, no Preferred account in a governing group, a target at or below threshold
/// minus margin, and both scores known with the target's clearly higher.
fn is_balancing(ctx: &Ctx) -> Option<AccountId> {
    let Proactive::Switch {
        to, return_home: false, ..
    } = proactive(ctx)
    else {
        return None;
    };
    let lw = lead(ctx, ctx.live?)?;
    (lw < effective_threshold(&ctx.governing).min(ctx.tuning.hard_limit_pct)).then_some(to)
}

fn balancing_broken(ctx: &Ctx) -> Option<String> {
    let to = is_balancing(ctx)?;
    let cooling = ctx
        .last_proactive_switch
        .is_some_and(|t| ctx.now - t < ctx.tuning.cooldown_s as i64 * 1000);
    if cooling {
        return Some("switched inside the cooldown".into());
    }
    let closing = ctx
        .observation(&to)
        .and_then(|o| closing_week(o, &ctx.models, ctx.now))
        .is_some_and(|c| c.pct < ctx.tuning.hard_limit_pct);
    if effective_mode(&ctx.governing) == Mode::Automatic
        && ctx.idle_ms < ctx.tuning.balance_idle_s as i64 * 1000
        && !closing
    {
        return Some("switched automatically while the environment was in use (target's week not closing)".into());
    }
    if ctx.governing.iter().any(|g| g.preferred.is_some()) {
        return Some("switched although a governing group has a Preferred account".into());
    }
    let max = effective_threshold(&ctx.governing) - effective_margin(&ctx.governing);
    let max = max.min(effective_threshold(&ctx.governing).min(ctx.tuning.hard_limit_pct) - 0.0001);
    if !has_headroom(ctx, &to, max) {
        return Some(format!("target has no room under {max:.0}% with a fresh reading"));
    }
    let score = |id: &AccountId| ctx.observation(id).and_then(|o| weekly_score(o, ctx.now));
    let live_score = match (score(ctx.live?), score(&to)) {
        (Some(l), Some(t)) if clearly_higher(t, l) => l,
        (l, t) => {
            return Some(format!(
                "scores live {l:?}, target {t:?} are unknown or not clearly apart"
            ))
        }
    };
    // The first account clearly ahead in ranking order: a tie never hides it.
    let first = rank_by_score(candidates(ctx, max))
        .into_iter()
        .find(|c| c.score.is_some_and(|s| clearly_higher(s, live_score)))
        .map(|c| c.id);
    (first.as_ref() != Some(&to)).then(|| format!("target {to:?} is not the first clearly ahead ({first:?})"))
}

/// A switch at the threshold never picks an unscored account while a scored one qualifies.
fn threshold_pick_broken(ctx: &Ctx) -> Option<String> {
    let Proactive::Switch {
        to, return_home: false, ..
    } = proactive(ctx)
    else {
        return None;
    };
    let lw = lead(ctx, ctx.live?)?;
    if lw < effective_threshold(&ctx.governing).min(ctx.tuning.hard_limit_pct) {
        return None;
    }
    let max = effective_threshold(&ctx.governing) - effective_margin(&ctx.governing);
    let scored = ctx.observation(&to).and_then(|o| weekly_score(o, ctx.now)).is_some();
    let any_scored = candidates(ctx, max).iter().any(|c| c.score.is_some());
    (any_scored && !scored).then(|| "threshold switch picked an unscored account over a scored one".into())
}

#[test]
fn decisions_keep_the_invariants_in_generated_situations() {
    let seeds: Vec<u64> = match std::env::var("QF_INVARIANT_SEED") {
        Ok(s) => vec![s.parse().expect("QF_INVARIANT_SEED is a number")],
        Err(_) => (1..=30_000).collect(),
    };
    for seed in seeds {
        if let Err(e) = check(seed) {
            panic!("seed {seed}: {e}\nreplay: QF_INVARIANT_SEED={seed} cargo test -p qf-policy invariants");
        }
    }
}

#[test]
fn the_generator_reaches_every_decision() {
    // Guard against a generator that never produces the interesting cases.
    let (mut switch, mut capacity, mut soonest, mut polled, mut balance, mut waited) = (0, 0, 0, 0, 0, 0);
    let mut closing = 0;
    for seed in 1..=30_000 {
        let w = generate(seed);
        let ctx = w.ctx();
        if !poll_before_recovery(&ctx).is_empty() {
            polled += 1;
        }
        if let Proactive::Switch { to, .. } = proactive(&ctx) {
            switch += 1;
            let hard = ctx.tuning.hard_limit_pct;
            if ctx
                .observation(&to)
                .and_then(|o| closing_week(o, &ctx.models, ctx.now))
                .is_some_and(|c| {
                    c.pct > effective_threshold(&ctx.governing) - effective_margin(&ctx.governing) && c.pct < hard
                })
            {
                closing += 1;
            }
        }
        if is_balancing(&ctx).is_some() {
            balance += 1;
        }
        // The wait as `check()` meets it: the same situation with the environment just busy.
        let busy = Ctx {
            idle_ms: 0,
            ..ctx.clone()
        };
        if matches!(proactive(&busy), Proactive::None(why) if why.contains("once this environment has been idle")) {
            waited += 1;
        }
        match recovery_target(&ctx) {
            RecoveryTarget::Capacity(_) => capacity += 1,
            RecoveryTarget::Soonest { .. } => soonest += 1,
            RecoveryTarget::None(_) => {}
        }
    }
    assert!(
        switch > 100
            && capacity > 100
            && soonest > 100
            && polled > 100
            && balance > 50
            && waited > 10
            && balance + waited > 100
            && closing > 20,
        "{switch} {capacity} {soonest} {polled} {balance} {waited} {closing}"
    );
}
