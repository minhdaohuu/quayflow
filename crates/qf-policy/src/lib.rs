//! Pure decision logic: eligibility, ranking, proactive trigger, pin, return home,
//! hard-limit confirmation, recovery target and soonest-available selection.
//! No I/O; every input comes in through [`Ctx`].

use qf_model::{
    Account, AccountId, Group, Health, ManagedLogin, Mode, Models, Observation, Pin, Rank, SessionInfo, Tuning, Window,
};

/// Everything a decision needs, for one credential environment.
#[derive(Debug, Clone)]
pub struct Ctx<'a> {
    pub now: i64,
    pub accounts: &'a [Account],
    /// Groups that govern the environment (running sessions' groups, or the default).
    pub governing: Vec<&'a Group>,
    /// Running sessions with their resolved group, for naming a blocker.
    pub sessions: &'a [SessionInfo],
    /// All groups (to look up a blocking session's group).
    pub all_groups: &'a [Group],
    pub observations: &'a [Observation],
    pub live: Option<&'a AccountId>,
    pub managed: &'a ManagedLogin,
    pub tuning: &'a Tuning,
    pub pin: Option<&'a Pin>,
    /// Time of the last proactive switch in this environment.
    pub last_proactive_switch: Option<i64>,
    /// The models the decision is for (plan compatibility, per-model windows): the session's
    /// for a recovery, the running sessions' for a proactive decision ([`Models`]).
    pub models: Models<'a>,
    /// Another operation (transition) is pending in the environment.
    pub busy_transition: bool,
    /// How long the environment has been idle (no busy session, no request), in ms.
    /// A weekly-balance switch waits until it reaches `tuning.balance_idle_s`.
    pub idle_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Exclusion {
    NotInGroup {
        group: String,
    },
    ManagedLogin,
    GroupConflict {
        session: String,
        group: String,
    },
    Health(Health),
    PlanIncompatible {
        model: String,
    },
    NoObservation,
    Stale {
        age_s: i64,
    },
    /// Dated ahead of the clock: the clock went back since it was read.
    DatedAhead,
    AtLimit {
        pct: f64,
        window: String,
    },
    NoHeadroom {
        pct: f64,
        window: String,
        needed: f64,
    },
    IsLive,
}

impl Exclusion {
    pub fn explain(&self) -> String {
        match self {
            Exclusion::NotInGroup { group } => format!("not in group \"{group}\""),
            Exclusion::ManagedLogin => {
                "refused by this environment's managed login enforcement (your organization's administrator controls it)".into()
            }
            Exclusion::GroupConflict { session, group } => {
                format!("session {session} works in group \"{group}\", which does not include this account")
            }
            Exclusion::Health(Health::StaleAccess) => "access token expired while idle and could not be refreshed yet; usage unknown".into(),
            Exclusion::Health(Health::RefreshRejected) => "sign-in expired (refresh rejected); reauthenticate".into(),
            Exclusion::Health(Health::VaultError) => "protected copy cannot be read".into(),
            Exclusion::Health(Health::Ok) => "ok".into(),
            Exclusion::PlanIncompatible { model } => format!("plan cannot serve model {model}"),
            Exclusion::NoObservation => "usage not observed yet".into(),
            Exclusion::DatedAhead => "usage unknown: the reading is dated in the future (the clock changed)".into(),
            Exclusion::Stale { age_s } => format!("usage unknown: last read {} ago, too old to count as room", fmt_age(*age_s)),
            Exclusion::AtLimit { pct, window } => format!("at its limit ({pct:.0}% {window})"),
            Exclusion::NoHeadroom { pct, window, needed } => {
                format!("{pct:.0}% {window}; needs {needed:.0}% or less to be worth a switch")
            }
            Exclusion::IsLive => "already live".into(),
        }
    }
}

pub fn fmt_age(s: i64) -> String {
    if s < 90 {
        format!("{s} s")
    } else if s < 5400 {
        format!("{} min", s / 60)
    } else {
        format!("{} h", s / 3600)
    }
}

/// The effective mode: most restrictive of the governing groups.
pub fn effective_mode(groups: &[&Group]) -> Mode {
    groups.iter().map(|g| g.mode).min().unwrap_or(Mode::Suggest)
}

pub fn effective_threshold(groups: &[&Group]) -> f64 {
    groups
        .iter()
        .map(|g| g.threshold)
        .fold(f64::INFINITY, f64::min)
        .min(100.0)
}

pub fn effective_margin(groups: &[&Group]) -> f64 {
    groups.iter().map(|g| g.margin).fold(0.0, f64::max)
}

/// Home account: only when every governing group names the same Preferred account.
pub fn effective_home<'a>(groups: &[&'a Group]) -> Option<&'a AccountId> {
    let first = groups.first()?.preferred.as_ref()?;
    groups
        .iter()
        .all(|g| g.preferred.as_ref() == Some(first))
        .then_some(first)
}

impl<'a> Ctx<'a> {
    pub fn account(&self, id: &AccountId) -> Option<&'a Account> {
        self.accounts.iter().find(|a| &a.id == id)
    }

    pub fn observation(&self, id: &AccountId) -> Option<&'a Observation> {
        self.observations.iter().find(|o| &o.account == id)
    }

    pub fn fresh_limit_s(&self, id: &AccountId) -> i64 {
        if self.live == Some(id) {
            self.tuning.live_fresh_s as i64
        } else {
            self.tuning.idle_fresh_s as i64
        }
    }

    /// Fresh binding window of an account, or the reason there is none.
    pub fn fresh_binding(&self, id: &AccountId) -> Result<(&'a Observation, &'a Window), Exclusion> {
        let o = self.observation(id).ok_or(Exclusion::NoObservation)?;
        if o.dated_ahead(self.now) {
            return Err(Exclusion::DatedAhead);
        }
        let age = o.age_ms(self.now) / 1000;
        if age > self.fresh_limit_s(id) {
            return Err(Exclusion::Stale { age_s: age });
        }
        let w = o.binding_for(&self.models).ok_or(Exclusion::NoObservation)?;
        Ok((o, w))
    }

    /// Permission-level checks shared by every kind of switch (not capacity).
    pub fn permitted(&self, id: &AccountId) -> Result<&'a Account, Exclusion> {
        let account = self.account(id).ok_or(Exclusion::NotInGroup { group: "?".into() })?;
        for g in &self.governing {
            if !g.contains(id) {
                // Name the session whose group refuses it, when one exists (FR-06 conflicts).
                if let Some(s) = self
                    .sessions
                    .iter()
                    .find(|s| s.group.as_deref() == Some(g.name.as_str()))
                {
                    if self.governing.len() > 1 {
                        return Err(Exclusion::GroupConflict {
                            session: s.display(),
                            group: g.name.clone(),
                        });
                    }
                }
                return Err(Exclusion::NotInGroup { group: g.name.clone() });
            }
        }
        if !self.managed.permits(account) {
            return Err(Exclusion::ManagedLogin);
        }
        match account.health {
            Health::RefreshRejected | Health::VaultError => return Err(Exclusion::Health(account.health)),
            _ => {}
        }
        // A switch moves every running session: the plan must serve each of their models.
        for model in self.models.list() {
            if account.unavailable_models.iter().any(|m| m.eq_ignore_ascii_case(model)) {
                return Err(Exclusion::PlanIncompatible { model: (*model).into() });
            }
        }
        Ok(account)
    }

    /// The blocking session for a destination, if a running session's group refuses it.
    pub fn blocker(&self, id: &AccountId) -> Option<&'a SessionInfo> {
        self.sessions.iter().find(|s| {
            s.group
                .as_deref()
                .and_then(|g| self.all_groups.iter().find(|x| x.name == g))
                .is_some_and(|g| !g.contains(id))
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: AccountId,
    pub pct: f64,
    pub window: String,
    pub rank: Rank,
    pub age_s: i64,
    /// Weekly score in percent per hour ([`weekly_score`]); `None` when it cannot be computed.
    pub score: Option<f64>,
    /// Its weekly window resets soon ([`closing_week`]): `pct` and `window` are then the fullest
    /// other window, and this is the week whose rest would be lost at its reset.
    pub closing: Option<Window>,
}

impl Candidate {
    /// The level to show: a candidate ranked at 0% because its only window is a closing week
    /// shows that week, never "0%".
    pub fn shown(&self) -> (f64, &str) {
        match &self.closing {
            Some(w) if w.key == self.window => (w.pct, w.key.as_str()),
            _ => (self.pct, self.window.as_str()),
        }
    }
}

/// A weekly window counts as closing when it resets within this many hours: whatever is left of
/// it is lost at the reset, so it is worth using up first.
pub const CLOSING_HOURS: f64 = 24.0;
/// A closing week is a switch target while at least this much of it is left (a switch costs the
/// sessions their prompt cache, so a sliver is not worth one).
pub const CLOSING_MIN_ROOM: f64 = 3.0;

fn is_weekly(w: &Window) -> bool {
    w.key == "7d" || w.key.starts_with("7d:")
}

fn by_pct(a: &&Window, b: &&Window) -> std::cmp::Ordering {
    a.pct.partial_cmp(&b.pct).unwrap_or(std::cmp::Ordering::Equal)
}

/// The fullest weekly window that applies to the model, when it resets within [`CLOSING_HOURS`]
/// (a known, future reset). Its unused allowance is lost at that reset. Of two equally full,
/// the one that resets first (a reset unknown last).
pub fn closing_week<'o>(o: &'o Observation, models: &Models, now: i64) -> Option<&'o Window> {
    let w = o
        .windows
        .iter()
        .filter(|w| is_weekly(w) && models.applies(w))
        .max_by(|a, b| {
            by_pct(a, b).then_with(|| b.resets_at.unwrap_or(i64::MAX).cmp(&a.resets_at.unwrap_or(i64::MAX)))
        })?;
    let reset = w.resets_at.filter(|r| *r > now)?;
    ((reset - now) as f64 <= CLOSING_HOURS * 3_600_000.0).then_some(w)
}

/// The window that says how full an account is for switching: the fullest window that applies to
/// the model, where a closing week counts only once it reaches the hard limit. The live account is
/// left when this window reaches the trigger, so a closing week is used up to the hard limit, and
/// accounts are ranked by it. `None` when a closing week below the limit is the only window.
pub fn lead_window<'o>(o: &'o Observation, models: &Models, now: i64, hard: f64) -> Option<&'o Window> {
    let closing = closing_week(o, models, now).filter(|c| c.pct < hard);
    o.windows
        .iter()
        .filter(|w| models.applies(w) && !closing.is_some_and(|c| std::ptr::eq(c, *w)))
        .max_by(by_pct)
}

/// The level of [`lead_window`]: its percent and key, or 0% of the closing week when that is the
/// only window (nothing else limits the account until that week is used up).
pub fn lead_level(o: &Observation, models: &Models, now: i64, hard: f64) -> (f64, String) {
    match lead_window(o, models, now, hard) {
        Some(w) => (w.pct, w.key.clone()),
        None => (
            0.0,
            closing_week(o, models, now)
                .map(|w| w.key.clone())
                .unwrap_or_else(|| "5h".into()),
        ),
    }
}

/// The level to show for an account: its [`lead_window`], or its closing week when that is the
/// only window (never "0%").
pub fn shown_level(o: &Observation, models: &Models, now: i64, hard: f64) -> (f64, String) {
    match lead_window(o, models, now, hard).or_else(|| closing_week(o, models, now)) {
        Some(w) => (w.pct, w.key.clone()),
        None => lead_level(o, models, now, hard),
    }
}

/// The live account's closing week while the live account stays for it: below the hard limit,
/// with the live lead level below the trigger. Return home waits for it (the rest of that week
/// is lost at its reset; home is still there after it).
pub fn closing_hold<'a>(ctx: &Ctx<'a>) -> Option<&'a Window> {
    let (o, _) = ctx.fresh_binding(ctx.live?).ok()?;
    let hard = ctx.tuning.hard_limit_pct;
    let trigger = effective_threshold(&ctx.governing).min(hard);
    let (lead, _) = lead_level(o, &ctx.models, ctx.now, hard);
    closing_week(o, &ctx.models, ctx.now).filter(|w| w.pct < hard && lead < trigger)
}

/// The fullest a closing week may be and still be worth a switch: [`CLOSING_MIN_ROOM`] left, and
/// below the hard limit.
pub fn closing_max(hard: f64) -> f64 {
    (100.0 - CLOSING_MIN_ROOM).min(hard - 0.0001)
}

/// Whether a reading leaves room for a switch: every window that applies to the model at or below
/// `max_pct`, except a closing week, which may be fuller as long as [`CLOSING_MIN_ROOM`] is left;
/// all of them below the hard limit. `Err`: the first window that does not, with what it needed.
pub fn headroom(o: &Observation, models: &Models, now: i64, hard: f64, max_pct: f64) -> Result<(), (f64, String, f64)> {
    let closing = closing_week(o, models, now);
    let max_pct = max_pct.min(hard - 0.0001);
    // A gate above 97% (threshold 100, or recovery's fallback) still admits it as any window.
    let closing_max = closing_max(hard).max(max_pct);
    for w in o.windows.iter().filter(|w| models.applies(w)) {
        let cap = if closing.is_some_and(|c| std::ptr::eq(c, w)) {
            closing_max
        } else {
            max_pct
        };
        // A percent that is not a number never counts as room.
        if w.pct.is_nan() || w.pct > cap {
            return Err((w.pct, w.key.clone(), cap));
        }
    }
    Ok(())
}

/// Shortest time to reset counted by the weekly score: an account about to reset scores at most
/// its room spread over this many hours, not without bound. It can still be the best target:
/// its room is lost at the reset, and after it the account has a full week.
pub const SCORE_MIN_HOURS: f64 = 5.0;
/// A balancing switch needs a candidate whose score is this many times the live account's...
pub const BALANCE_RATIO: f64 = 1.5;
/// ...and at least this much higher, in percent per day. Scores closer than this are a tie.
pub const BALANCE_GAP_PER_DAY: f64 = 5.0;

/// Weekly score of a reading, in percent per hour: the 7d room left divided by the hours
/// until the 7d window resets (at least [`SCORE_MIN_HOURS`]). The account whose unused weekly
/// allowance would be lost soonest scores highest. `None` without a 7d window or a future
/// reset time: nothing is guessed.
pub fn weekly_score(o: &Observation, now: i64) -> Option<f64> {
    let w = o.windows.iter().find(|w| w.key == "7d" && w.pct.is_finite())?;
    let reset = w.resets_at.filter(|r| *r > now)?;
    let hours = ((reset - now) as f64 / 3_600_000.0).max(SCORE_MIN_HOURS);
    Some((100.0 - w.pct).max(0.0) / hours)
}

/// Whether score `a` is clearly higher than `b` (the balancing trigger's hysteresis).
pub fn clearly_higher(a: f64, b: f64) -> bool {
    a >= b * BALANCE_RATIO && (a - b) * 24.0 >= BALANCE_GAP_PER_DAY
}

pub use qf_model::fmt_span;

/// Rank candidates: lowest binding first; within 10 points of the best, rank decides.
pub fn rank_candidates(mut c: Vec<Candidate>) -> Vec<Candidate> {
    c.sort_by(|a, b| a.pct.partial_cmp(&b.pct).unwrap_or(std::cmp::Ordering::Equal));
    let Some(best) = c.first().map(|x| x.pct) else { return c };
    let (mut close, rest): (Vec<Candidate>, Vec<Candidate>) = c.into_iter().partition(|x| x.pct - best <= 10.0);
    close.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then(a.pct.partial_cmp(&b.pct).unwrap_or(std::cmp::Ordering::Equal))
    });
    close.extend(rest);
    close
}

/// Rank candidates for a proactive switch: scored ones first, highest score first. Scores
/// within [`BALANCE_GAP_PER_DAY`] of the best are a tie, ordered by [`rank_candidates`] (the
/// most five-hour room first, rank deciding within 10 points), so a tie never goes to an
/// account about to reach the threshold. Unscored ones follow, in [`rank_candidates`] order.
pub fn rank_by_score(c: Vec<Candidate>) -> Vec<Candidate> {
    let (mut scored, unscored): (Vec<Candidate>, Vec<Candidate>) = c.into_iter().partition(|x| x.score.is_some());
    let score = |x: &Candidate| x.score.unwrap_or(0.0);
    let by_score = |a: &Candidate, b: &Candidate| score(b).partial_cmp(&score(a)).unwrap_or(std::cmp::Ordering::Equal);
    scored.sort_by(by_score);
    if let Some(best) = scored.first().map(score) {
        let (close, rest): (Vec<Candidate>, Vec<Candidate>) = scored
            .into_iter()
            .partition(|x| (best - score(x)) * 24.0 < BALANCE_GAP_PER_DAY);
        let mut close = rank_candidates(close);
        close.extend(rest);
        scored = close;
    }
    scored.extend(rank_candidates(unscored));
    scored
}

fn rank_in(groups: &[&Group], id: &AccountId) -> Rank {
    groups.iter().map(|g| g.rank_of(id)).max().unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Proactive {
    /// Nothing to do, with the explanation shown in /quay.
    None(String),
    /// No decision: the live account's usage is unknown (no reading, or a stale one). Says
    /// nothing about whether a switch is needed, so a suggestion already made may stay.
    Unknown(String),
    Switch {
        to: AccountId,
        reason: String,
        return_home: bool,
    },
}

/// Per-account explanation used by the Overview (eligible or why not).
pub fn explain_all(ctx: &Ctx) -> Vec<(AccountId, Result<String, Exclusion>)> {
    let threshold = effective_threshold(&ctx.governing);
    let margin = effective_margin(&ctx.governing);
    ctx.accounts
        .iter()
        .map(|a| {
            let r = (|| {
                if ctx.live == Some(&a.id) {
                    return Err(Exclusion::IsLive);
                }
                ctx.permitted(&a.id)?;
                let (o, w) = ctx.fresh_binding(&a.id)?;
                let hard = ctx.tuning.hard_limit_pct;
                if w.pct >= hard {
                    return Err(Exclusion::AtLimit {
                        pct: w.pct,
                        window: w.key.clone(),
                    });
                }
                let gate = (threshold - margin).min(threshold.min(hard) - 0.0001);
                if let Err((pct, window, needed)) = headroom(o, &ctx.models, ctx.now, hard, gate) {
                    return Err(Exclusion::NoHeadroom { pct, window, needed });
                }
                let week = weekly_score(o, ctx.now)
                    .map(|s| format!("; weekly {:.0}%/day", s * 24.0))
                    .unwrap_or_default();
                let closing = closing_week(o, &ctx.models, ctx.now)
                    .map(|c| {
                        format!(
                            "; week closes in {} with {:.0}% left",
                            fmt_span(c.resets_at.unwrap_or(ctx.now) - ctx.now),
                            (100.0 - c.pct).max(0.0)
                        )
                    })
                    .unwrap_or_default();
                // An account whose only window is a closing week shows that week, never "0%".
                let (pct, key) = shown_level(o, &ctx.models, ctx.now, hard);
                Ok(format!(
                    "{pct:.0}% {} ({} old){week}{closing}",
                    qf_model::window_name(&key),
                    fmt_age(o.age_ms(ctx.now) / 1000)
                ))
            })();
            (a.id.clone(), r)
        })
        .collect()
}

/// Permitted, fresh accounts of the governing group (not the live one) with room under
/// `max_pct` in every window ([`headroom`]: a closing week may be fuller), and always below the
/// hard limit: a configuration whose threshold minus margin reaches the hard limit never makes an
/// account at its limit a target. Each is ranked by its [`lead_level`], not by a closing week.
fn candidates(ctx: &Ctx, max_pct: f64) -> Vec<Candidate> {
    let hard = ctx.tuning.hard_limit_pct;
    let mut out = vec![];
    for g in ctx.governing.first().map(|g| g.accounts.as_slice()).unwrap_or(&[]) {
        if ctx.live == Some(g) || ctx.permitted(g).is_err() {
            continue;
        }
        if let Ok((o, w)) = ctx.fresh_binding(g) {
            if w.pct < hard && headroom(o, &ctx.models, ctx.now, hard, max_pct).is_ok() {
                // A closing week is left out of the ranking only while it is worth a switch (at least
                // `CLOSING_MIN_ROOM` left); with less, the account ranks by its fullest window, so a
                // sliver of a week never puts it ahead of accounts with real room.
                let usable = closing_week(o, &ctx.models, ctx.now).filter(|c| c.pct <= closing_max(hard));
                let (pct, window) = match usable {
                    Some(_) => lead_level(o, &ctx.models, ctx.now, hard),
                    None => (w.pct, w.key.clone()),
                };
                out.push(Candidate {
                    id: g.clone(),
                    pct,
                    window,
                    rank: rank_in(&ctx.governing, g),
                    age_s: o.age_ms(ctx.now) / 1000,
                    score: weekly_score(o, ctx.now),
                    closing: usable.cloned(),
                });
            }
        }
    }
    rank_candidates(out)
}

/// "; its week (87%) resets in 5 h, so the rest is used first" for a candidate in its closing
/// week, else "".
pub fn closing_note(c: &Candidate, now: i64) -> String {
    c.closing
        .as_ref()
        .map(|w| {
            format!(
                "; its week ({:.0}%) resets in {}, so the rest is used first",
                w.pct,
                fmt_span(w.resets_at.unwrap_or(now) - now)
            )
        })
        .unwrap_or_default()
}

/// Whether a pin still holds (FR-07): before expiry, while the pinned account is live,
/// and while it is below the pin-release level.
pub fn pin_holds(ctx: &Ctx) -> bool {
    let Some(pin) = ctx.pin else { return false };
    if ctx.now >= pin.until || ctx.live != Some(&pin.account) {
        return false;
    }
    match ctx.fresh_binding(&pin.account) {
        Ok((_, w)) => w.pct < ctx.tuning.pin_release_pct,
        Err(_) => true,
    }
}

/// Pin expiry for a manual switch: pin period or the account's binding reset, whichever is first.
pub fn pin_until(now: i64, tuning: &Tuning, binding_reset: Option<i64>) -> i64 {
    let by_time = now + tuning.pin_minutes as i64 * 60_000;
    match binding_reset {
        Some(r) if r > now => by_time.min(r),
        _ => by_time,
    }
}

/// Proactive decision (threshold trigger or return home). Mode handling is the caller's:
/// Suggest records it, Automatic switches, Manual ignores it.
pub fn proactive(ctx: &Ctx) -> Proactive {
    if ctx.governing.is_empty() {
        return Proactive::None("no group governs this environment".into());
    }
    if ctx.busy_transition {
        return Proactive::None("a transition is in progress".into());
    }
    let Some(live) = ctx.live else {
        return Proactive::None("no registered login is live".into());
    };
    if let Err(e) = ctx.permitted(live) {
        // The live account itself is outside the governing groups: never auto-move on that basis.
        return Proactive::None(format!("live account: {}", e.explain()));
    }
    let threshold = effective_threshold(&ctx.governing);
    let margin = effective_margin(&ctx.governing);
    // A last switch "in the future" (the clock went back) holds at most one cooldown.
    let cooldown_ms = ctx.tuning.cooldown_s as i64 * 1000;
    let cooldown_left = ctx
        .last_proactive_switch
        .map(|t| (cooldown_ms - (ctx.now - t)).min(cooldown_ms))
        .filter(|left| *left > 0);
    let live_label = ctx.account(live).map(|a| a.label.as_str()).unwrap_or("?");

    let (live_obs, live_w) = match ctx.fresh_binding(live) {
        Ok(v) => v,
        Err(e) => return Proactive::Unknown(format!("{live_label}: {}; not deciding on unknown data", e.explain())),
    };

    if pin_holds(ctx) {
        let until = ctx.pin.map(|p| qf_model::time::to_rfc3339(p.until)).unwrap_or_default();
        return Proactive::None(format!(
            "{live_label} at {:.0}% {}, pinned by you until {until} (/quay unpin)",
            live_w.pct,
            qf_model::window_name(&live_w.key)
        ));
    }

    let hard = ctx.tuning.hard_limit_pct;
    // The switch point never lies above the hard limit (threshold 100 with hard limit 99, or a
    // lowered hard limit): an account the configuration counts as at its limit is moved.
    let trigger = threshold.min(hard);
    // A move made while the live account is below the trigger (return home, weekly balance)
    // goes only to an account strictly below the trigger: with margin 0 an account exactly at
    // the threshold would be moved away again at the next cooldown, and back, and so on.
    let target_max = (threshold - margin).min(trigger - 0.0001);
    // The live account is measured by its lead window: a closing week counts only at the hard
    // limit, so the rest of a week about to reset is used before moving on.
    let (lead_pct, lead_key) = lead_level(live_obs, &ctx.models, ctx.now, hard);
    let live_closing = closing_week(live_obs, &ctx.models, ctx.now).filter(|w| w.pct < hard);
    let closing_text = live_closing
        .map(|w| {
            format!(
                "; its week ({:.0}%) resets in {} and is used first",
                w.pct,
                fmt_span(w.resets_at.unwrap_or(ctx.now) - ctx.now)
            )
        })
        .unwrap_or_default();

    // Return home first: the Preferred account has room again. Not while the live account stays
    // for its closing week: its rest is lost at the reset, and home is still there after it.
    // When the live account is being left anyway (its lead level reached the trigger), home is
    // the place to go: one switch, not one elsewhere and another home after the cooldown.
    if let Some(home) = effective_home(&ctx.governing).filter(|_| closing_hold(ctx).is_none()) {
        if home != live && ctx.permitted(home).is_ok() {
            if let Ok((ho, hw)) = ctx.fresh_binding(home) {
                if hw.pct < hard && headroom(ho, &ctx.models, ctx.now, hard, target_max).is_ok() {
                    if let Some(left) = cooldown_left {
                        return Proactive::None(format!("return home waits for cooldown ({} s)", left / 1000));
                    }
                    let home_label = ctx.account(home).map(|a| a.label.as_str()).unwrap_or("?");
                    let (hp, hk) = shown_level(ho, &ctx.models, ctx.now, hard);
                    return Proactive::Switch {
                        to: home.clone(),
                        reason: format!(
                            "home account {home_label} has room again: {hp:.0}% {} ({} old)",
                            qf_model::window_name(&hk),
                            fmt_age(ho.age_ms(ctx.now) / 1000)
                        ),
                        return_home: true,
                    };
                }
            }
        }
    }

    // Shown: the closing week itself when it is the only window, never "0%".
    let (shown_pct, shown_key) = shown_level(live_obs, &ctx.models, ctx.now, hard);
    if lead_pct < trigger {
        let below = format!(
            "{live_label} at {shown_pct:.0}% {} ({} old), below {trigger:.0}%{closing_text}",
            qf_model::window_name(&shown_key),
            fmt_age(live_obs.age_ms(ctx.now) / 1000)
        );
        return balance(ctx, live_obs, live_label, target_max, cooldown_left, below);
    }
    if let Some(left) = cooldown_left {
        return Proactive::None(format!(
            "{live_label} at {shown_pct:.0}% {}; cooldown {} s after the last switch",
            qf_model::window_name(&shown_key),
            left / 1000
        ));
    }
    // A target strictly below the live account's level (margin 0 would otherwise move to an
    // account at the same level and back at every cooldown), measured the same way.
    let gate = (threshold - margin).min(lead_pct - 0.0001);
    let picks = rank_by_score(candidates(ctx, gate));
    match picks.first() {
        None => Proactive::None(format!(
            "{live_label} at {lead_pct:.0}% {}, but no approved account has {:.0}% or less with a fresh observation; continuing",
            qf_model::window_name(&lead_key),
            (threshold - margin).min(lead_pct)
        )),
        Some(c) => {
            let to_label = ctx.account(&c.id).map(|a| a.label.as_str()).unwrap_or("?");
            Proactive::Switch {
                to: c.id.clone(),
                reason: format!(
                    "{live_label} at {lead_pct:.0}% {} >= {trigger:.0}%; {to_label} at {:.0}% {} ({} old){}",
                    qf_model::window_name(&lead_key),
                    c.shown().0,
                    qf_model::window_name(c.shown().1),
                    fmt_age(c.age_s),
                    closing_note(c, ctx.now)
                ),
                return_home: false,
            }
        }
    }
}

/// The weekly balancing trigger, below the threshold: switch when an eligible account's weekly
/// score is clearly higher than the live account's. Not with a Preferred account in a governing
/// group (return home decides there), and never on a live account without a score.
fn balance(
    ctx: &Ctx,
    live_obs: &Observation,
    live_label: &str,
    max_pct: f64,
    cooldown_left: Option<i64>,
    below: String,
) -> Proactive {
    if ctx.governing.iter().any(|g| g.preferred.is_some()) {
        return Proactive::None(below);
    }
    let Some(live_score) = weekly_score(live_obs, ctx.now) else {
        return Proactive::None(below);
    };
    let picks = rank_by_score(candidates(ctx, max_pct));
    if picks.iter().all(|c| c.score.is_none()) {
        // Nothing to compare with: never "balanced" from readings that are missing or stale.
        return Proactive::None(below);
    }
    // The first in ranking order that is clearly ahead: a tie-ranked account that is not
    // clearly ahead never hides one that is.
    let Some((c, score)) = picks
        .into_iter()
        .find_map(|c| c.score.filter(|s| clearly_higher(*s, live_score)).map(|s| (c, s)))
    else {
        return Proactive::None(format!("{below}; weekly use is balanced"));
    };
    let to_label = ctx.account(&c.id).map(|a| a.label.as_str()).unwrap_or("?");
    if let Some(left) = cooldown_left {
        return Proactive::None(format!(
            "{below}; weekly balance would move to {to_label}, cooldown {} s after the last switch",
            left / 1000
        ));
    }
    // Balancing is rarely urgent: an automatic switch while sessions are working throws away
    // their prompt cache, so it waits until the cache has expired on its own. Not for a target
    // whose week is closing: sessions that never pause would wait past its reset, and its rest is
    // lost then. A suggestion does not wait: the person picks the moment by accepting it.
    let idle_needed = ctx.tuning.balance_idle_s as i64 * 1000;
    if effective_mode(&ctx.governing) == Mode::Automatic && ctx.idle_ms < idle_needed && c.closing.is_none() {
        return Proactive::None(format!(
            "{below}; weekly balance would move to {to_label} once this environment has been idle {}",
            fmt_span(idle_needed)
        ));
    }
    let week = |o: &Observation| {
        o.windows
            .iter()
            .find(|w| w.key == "7d")
            .map(|w| {
                format!(
                    "{:.0}% of its week left, resets in {}",
                    (100.0 - w.pct).max(0.0),
                    fmt_span(w.resets_at.unwrap_or(ctx.now) - ctx.now)
                )
            })
            .unwrap_or_default()
    };
    let to_week = ctx.observation(&c.id).map(week).unwrap_or_default();
    let urgency = if c.closing.is_some() {
        "; used before it resets"
    } else {
        ""
    };
    Proactive::Switch {
        to: c.id.clone(),
        reason: format!(
            "weekly balance: {to_label} has {to_week} ({:.0}%/day){urgency}; {live_label} has {} ({:.0}%/day)",
            score * 24.0,
            week(live_obs),
            live_score * 24.0
        ),
        return_home: false,
    }
}

/// Hard-limit confirmation (FR-15 step 1): the session's own rate limits first,
/// then a fresh engine observation of the live account.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitEvidence {
    pub confirmed: bool,
    pub detail: String,
}

pub fn confirm_limit(ctx: &Ctx, session_pcts: &[(String, f64)], simulated: bool) -> LimitEvidence {
    let hard = ctx.tuning.hard_limit_pct;
    if simulated {
        return LimitEvidence {
            confirmed: true,
            detail: "simulated usage limit".into(),
        };
    }
    if let Some((kind, pct)) = session_pcts
        .iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    {
        return LimitEvidence {
            confirmed: *pct >= hard,
            detail: format!("{pct:.0}% {kind} as seen by the session"),
        };
    }
    let Some(live) = ctx.live else {
        return LimitEvidence {
            confirmed: false,
            detail: "no registered login is live".into(),
        };
    };
    match ctx.fresh_binding(live) {
        Ok((o, w)) => LimitEvidence {
            confirmed: w.pct >= hard,
            detail: format!(
                "{:.0}% {} ({} old)",
                w.pct,
                qf_model::window_name(&w.key),
                fmt_age(o.age_ms(ctx.now) / 1000)
            ),
        },
        Err(e) => LimitEvidence {
            confirmed: false,
            detail: format!("usage unknown: {}", e.explain()),
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecoveryTarget {
    /// An account with known remaining allowance.
    Capacity(Candidate),
    /// Every eligible account is exhausted: the one available soonest.
    Soonest {
        id: AccountId,
        available_at: i64,
    },
    None(String),
}

/// When an account becomes available: the latest reset among its exhausted windows.
/// `None` when an exhausted window has no known reset time.
pub fn available_at(o: &Observation, hard: f64, now: i64) -> Option<i64> {
    available_at_for(o, hard, now, &Models::any())
}

/// [`available_at`] counting only the windows that apply to the session's model: an
/// exhausted weekly window of another model does not delay this session.
pub fn available_at_for(o: &Observation, hard: f64, now: i64, models: &Models) -> Option<i64> {
    let mut latest = now;
    for w in o.windows.iter().filter(|w| w.pct >= hard && models.applies(w)) {
        latest = latest.max(w.resets_at?);
    }
    Some(latest)
}

/// When the live account, whose usage limit was just confirmed, becomes available again:
/// the latest future reset among its exhausted windows. `None` (unknown, possibly far) when
/// its observation shows no exhausted window with a future reset (it predates the limit, or
/// the reset has passed and the limit was hit again) or an exhausted window has no reset time.
fn live_limited_until(o: &Observation, hard: f64, now: i64, models: &Models) -> Option<i64> {
    let mut latest = None;
    for w in o.windows.iter().filter(|w| w.pct >= hard && models.applies(w)) {
        match w.resets_at {
            Some(r) if r > now => latest = Some(latest.map_or(r, |l: i64| l.max(r))),
            Some(_) => {}
            None => return None,
        }
    }
    latest
}

/// Permitted accounts of the governing group, other than the live one, whose capacity is
/// unknown: no reading, or one past its freshness limit. (A fresh reading that only lacks a
/// window for this model is not listed: polling it again would not add one.)
pub fn unknown_capacity(ctx: &Ctx) -> Vec<AccountId> {
    let members = ctx.governing.first().map(|g| g.accounts.as_slice()).unwrap_or(&[]);
    members
        .iter()
        .filter(|id| ctx.live != Some(*id) && ctx.permitted(id).is_ok())
        .filter(|id| {
            ctx.observation(id)
                .is_none_or(|o| o.dated_ahead(ctx.now) || o.age_ms(ctx.now) / 1000 > ctx.fresh_limit_s(id))
        })
        .cloned()
        .collect()
}

/// Accounts a recovery polls before deciding: those of unknown capacity, unless an account
/// with known room already exists. A `Soonest` or `None` target is decided only after asking
/// them, so an account at its limit never wins over one whose room was simply not read.
pub fn poll_before_recovery(ctx: &Ctx) -> Vec<AccountId> {
    if matches!(recovery_target(ctx), RecoveryTarget::Capacity(_)) {
        return vec![];
    }
    unknown_capacity(ctx)
}

/// The live account, when a limit is not confirmed only because its usage is unknown: the
/// session saw no percentages, and the engine has no reading of it or one past its freshness
/// limit. A recovery reads it once and asks `confirm_limit` again; the confirmation itself
/// stays strict (a fresh reading at the limit).
pub fn live_usage_unknown(ctx: &Ctx, session_pcts: &[(String, f64)], simulated: bool) -> Option<AccountId> {
    if simulated || !session_pcts.is_empty() {
        return None;
    }
    let live = ctx.live?;
    ctx.observation(live)
        .is_none_or(|o| o.dated_ahead(ctx.now) || o.age_ms(ctx.now) / 1000 > ctx.fresh_limit_s(live))
        .then(|| live.clone())
}

pub fn recovery_target(ctx: &Ctx) -> RecoveryTarget {
    let hard = ctx.tuning.hard_limit_pct;
    // Accounts with room to gain are picked as a proactive switch picks (weekly score), so a
    // balancing switch does not move again right after a recovery. Otherwise any room below
    // the hard limit, the most first.
    // Below the trigger too (margin 0): an account exactly at the threshold would be moved
    // away again at the next cooldown.
    let threshold = effective_threshold(&ctx.governing);
    let max_room = (threshold - effective_margin(&ctx.governing)).min(threshold.min(hard) - 0.0001);
    let picks = rank_by_score(candidates(ctx, max_room));
    if let Some(c) = picks
        .into_iter()
        .next()
        .or_else(|| candidates(ctx, hard - 0.0001).into_iter().next())
    {
        return RecoveryTarget::Capacity(c);
    }
    // All exhausted: soonest available among permitted accounts whose observation shows an
    // exhausted window (age does not matter for a reset time already known). An account
    // without one is not a candidate only because its reading is stale or missing: its
    // availability is unknown, never "now" (stale is never zero).
    let mut best: Option<(AccountId, i64)> = None;
    let members = ctx.governing.first().map(|g| g.accounts.clone()).unwrap_or_default();
    for id in members.iter() {
        if ctx.live == Some(id) || ctx.permitted(id).is_err() {
            continue;
        }
        let Some(o) = ctx.observation(id) else { continue };
        if !o.windows.iter().any(|w| w.pct >= hard && ctx.models.applies(w)) {
            continue;
        }
        if let Some(at) = available_at_for(o, hard, ctx.now, &ctx.models) {
            if best.as_ref().is_none_or(|(_, b)| at < *b) {
                best = Some((id.clone(), at));
            }
        }
    }
    // The live account's own availability: switching only helps if another opens sooner.
    // Its limit is confirmed, so it is never "available now"; without a known future reset
    // its availability is unknown, and an account with a known reset is preferred.
    let live_at = ctx
        .live
        .and_then(|l| ctx.observation(l))
        .and_then(|o| live_limited_until(o, hard, ctx.now, &ctx.models));
    match best {
        Some((id, at)) if live_at.is_none_or(|l| at < l) => RecoveryTarget::Soonest { id, available_at: at },
        Some(_) => {
            RecoveryTarget::None("the current account becomes available soonest; Claude's own wait applies".into())
        }
        None => RecoveryTarget::None("no approved account has known capacity or a known reset time".into()),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod invariants;
