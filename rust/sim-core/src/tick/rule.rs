//! How a group is run (`zombiesim/rule.py`).
//!
//! Once a day, for every enclave and band with its leader at home and four or more adults: a
//! style of rule (strong, fear, council), from who is in it and how they feel about each other;
//! rivals who court the others when the leader looks weak, and challenge once more of the group
//! trusts them; councils that hand power over when they starve; contested successions; and a
//! leader out on a raid who is still the leader when they come home.

use super::decide::{self, first_max, Group, World};
use super::encounter::{self, Ctx, M_INSIDE};
use super::gunfight::{self, D_HUMAN};
use super::outcome;
use super::scarcity;
use super::social::{f1, food_days, kf, trust_now, Tally};
use super::undead::{counter_add, trust_adjust};
use super::{Ev, Run};
use crate::error::Result;
use crate::rng::Generator;

pub(crate) fn on(r: &Run) -> bool {
    r.cfg.b_opt("rule.enabled", false).unwrap_or(false)
}

/// How the group is run, as far as it matters ("" with the rule system off).
pub(crate) fn style(r: &Run, k: usize) -> &str {
    if on(r) {
        &r.snap.sim.social.groups.0[k].1.style
    } else {
        ""
    }
}

pub(crate) fn grp<'a>(r: &'a Run, w: &World, gid: i64) -> Option<&'a Group> {
    w.gix.get(&gid).map(|&k| &r.snap.sim.social.groups.0[k].1)
}

pub(crate) fn grp_mut<'a>(r: &'a mut Run, w: &World, gid: i64) -> &'a mut Group {
    &mut r.snap.sim.social.groups.0[w.gix[&gid]].1
}

pub(crate) fn alive_members(r: &Run, g: &Group) -> Vec<usize> {
    g.members.iter().map(|&m| m as usize).filter(|&m| r.snap.sim.H.alive.data[m]).collect()
}

/// Inside `b` now.
pub(crate) fn at(r: &Run, p: usize, b: i64) -> bool {
    let h = &r.snap.sim.H;
    h.alive.data[p] && i64::from(h.b.data[p]) == b && h.mode.data[p] == M_INSIDE
}

/// Where the group is: an enclave's base, or wherever a band's leader is indoors (-1: nowhere).
pub(crate) fn place(r: &Run, g: &Group) -> i64 {
    if g.kind == "enclave" && g.base_b >= 0 {
        return g.base_b;
    }
    let (h, l) = (&r.snap.sim.H, g.leader as usize);
    if h.mode.data[l] == M_INSIDE {
        i64::from(h.b.data[l])
    } else {
        -1
    }
}

fn adults(r: &Run, g: &Group, b: i64) -> Vec<usize> {
    let h = &r.snap.sim.H;
    alive_members(r, g).into_iter().filter(|&m| !h.dependent.data[m] && h.age.data[m] >= 16 && at(r, m, b)).collect()
}

/// `k` of them, or all.
pub(crate) fn sample(g: &mut Generator, people: &[usize], k: usize) -> Result<Vec<usize>> {
    if people.len() <= k {
        return Ok(people.to_vec());
    }
    Ok(g.choice_without_replacement(people.len(), k, true)?.into_iter().map(|i| people[i as usize]).collect())
}

/// What `judges` think of `p`, on average.
pub(crate) fn standing(r: &mut Run, p: usize, judges: &[usize]) -> Result<f64> {
    let (mut sum, mut n) = (0.0, 0);
    for &o in judges {
        if o != p {
            sum += trust_now(r, o, p)?;
            n += 1;
        }
    }
    Ok(sum / f64::from(n.max(1)))
}

/// Trait `f` of person `p`.
fn harsh(r: &Run, l: usize) -> Result<bool> {
    let h = &r.snap.sim.H;
    Ok(f1(&h.violence, l) / 10.0 + (10.0 - f1(&h.compassion, l)) / 10.0 >= kf(r, "rule.fear_harshness")?)
}

/// `Rule.daily`
pub(crate) fn daily(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let ids: Vec<i64> = r.snap.sim.social.groups.0.iter().map(|x| x.0).collect();
    let mut changed = 0;
    for (_, gr) in &mut r.snap.sim.social.groups.0 {
        if gr.kind != "enclave" {
            continue;
        }
        // leader changes, as the group lives them (a leader out on a raid is still its leader)
        let lead = if gr.away_leader >= 0 { gr.away_leader } else { gr.leader };
        changed += i64::from(gr.seen_leader != -1 && gr.seen_leader != lead);
        gr.seen_leader = lead;
    }
    if changed > 0 {
        counter_add(r, "leader_changes", changed);
    }
    for gid in ids {
        let Some(gr) = grp(r, w, gid) else { continue };
        if gr.kind != "enclave" && gr.kind != "band" {
            continue;
        }
        let enclave = gr.kind == "enclave";
        if gr.away_leader >= 0 {
            still_away(r, w, g, gid)?;
            continue;
        }
        if !on(r) {
            continue;
        }
        if gr.pending_split.is_some() {
            after_succession(r, w, g, gid, t)?;
        }
        if grp(r, w, gid).is_none() || (enclave && gone_too_long(r, w, gid)?) {
            continue;
        }
        group_day(r, w, g, gid, t)?;
    }
    Ok(())
}

/// Everyone who has a say today, and who they are judged by.
struct Room {
    gid: i64,
    b: i64,
    adults: Vec<usize>,
    judges: Vec<usize>,
    /// what the others think of the leader
    support: f64,
}

fn group_day(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, t: &mut Tally) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    let l = gr.leader as usize;
    let b = place(r, gr);
    if b < 0 || !at(r, l, b) {
        return Ok(());
    }
    let adults = adults(r, gr, b);
    if adults.len() < 4 {
        return Ok(());
    }
    let days = food_days(r, &alive_members(r, gr), b);
    let judges = sample(g, &adults, 14)?;
    let support = standing(r, l, &judges)?;
    let room = Room { gid, b, adults, judges, support };
    set_style(r, w, g, &room, l, days)?;
    let gr = grp(r, w, gid).unwrap();
    if gr.leader == l as i64 && gr.style != "council" {
        rival(r, w, g, &room, l, t)?;
    }
    Ok(())
}

// ------------------------------------------------------------------ style

/// `Rule._set_style`
fn set_style(r: &mut Run, w: &World, g: &mut Generator, a: &Room, l: usize, days: f64) -> Result<()> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let (old, ration, since) = {
        let gr = grp(r, w, a.gid).unwrap();
        (gr.style.clone(), gr.ration, gr.style_tick)
    };
    if old == "council"
        && days < kf(r, "rule.council_starve_days")?
        && ration < 1.0
        && a.adults.len() >= 5
        && g.random() < kf(r, "rule.council_starve_prob")?
    {
        // a starving council hands power to whoever promises to fix it
        let h = &r.snap.sim.H;
        let mut who: Vec<(usize, f64)> = a
            .adults
            .iter()
            .filter(|&&m| m != l)
            .map(|&m| {
                let sc = f1(&h.leadership, m) + f1(&h.nerve, m) + 0.3 * f1(&h.violence, m);
                (m, sc - decide::youth(h.age.data[m]))
            })
            .collect();
        decide::first_in_line(h, &mut who);
        let p = first_max(&who);
        let new = if harsh(r, p)? { "fear" } else { "strong" };
        lead(r, w, a.gid, p);
        let gr = grp_mut(r, w, a.gid);
        gr.style = new.into();
        gr.style_tick = tick;
        r.log(
            Ev::new("rule")
                .i("g", a.gid)
                .i("a", p as i64)
                .i("b", l as i64)
                .i("bld", a.b)
                .s("style", new)
                .s("was", &old)
                .s("why", "hunger")
                .f("food_days", days),
        );
        for &m in &a.adults {
            if m != p && f1(&r.snap.sim.H.independence, m) >= 7.0 {
                trust_adjust(r, m as i64, p as i64, -0.5, "took over")?;
            }
        }
        return Ok(());
    }
    let new = if harsh(r, l)? {
        "fear"
    } else {
        let others: Vec<usize> = a.judges.iter().copied().filter(|&m| m != l).collect();
        let ten = &others[..others.len().min(10)];
        let (mut mutual, mut pairs) = (0.0, 0);
        for &i in ten {
            for &j in ten {
                if i != j {
                    mutual += trust_now(r, i, j)?;
                    pairs += 1;
                }
            }
        }
        mutual /= f64::from(pairs.max(1));
        let mut top = 0.0f64;
        for &m in &others {
            top = top.max(standing(r, m, &a.judges)?);
        }
        let h = &r.snap.sim.H;
        let kind = a.adults.iter().map(|&m| f1(&h.compassion, m) + f1(&h.sociability, m)).sum::<f64>()
            / (2 * a.adults.len()) as f64;
        // harder to start a council than to keep one going
        let slack = if old == "council" { 1.0 } else { 0.0 };
        let council = a.adults.len() >= 5
            && mutual >= kf(r, "rule.council_trust")? - 0.3 * slack
            && a.support - top < kf(r, "rule.council_gap")? + 0.7 * slack
            && kind >= kf(r, "rule.council_kindness")? - 0.4 * slack
            && f1(&h.compassion, l) >= 6.0 - slack
            && f1(&h.leadership, l) < kf(r, "rule.council_max_leadership")? + slack;
        if council {
            "council"
        } else {
            "strong"
        }
    };
    if new == old || (!old.is_empty() && tick - since < kf(r, "rule.style_gap_days")? as i64 * tpd) {
        return Ok(());
    }
    let gr = grp_mut(r, w, a.gid);
    gr.style = new.into();
    gr.style_tick = tick;
    // one leader, followed: the usual, not news
    if !old.is_empty() || new != "strong" {
        let mut ev = Ev::new("rule").i("g", a.gid).i("a", l as i64).i("bld", a.b).s("style", new);
        if !old.is_empty() {
            ev = ev.s("was", &old);
        }
        r.log(ev.f("support", a.support).i("n", a.adults.len() as i64));
    }
    Ok(())
}

/// `p` leads now; whoever follows a leader isn't one.
pub(crate) fn lead(r: &mut Run, w: &World, gid: i64, p: usize) {
    let old = std::mem::replace(&mut grp_mut(r, w, gid).leader, p as i64) as usize;
    let h = &mut r.snap.sim.H;
    if h.action.data[p] == decide::A_FOLLOW {
        h.action.data[p] = decide::A_STAY;
        h.decide_now.data[p] = true;
    }
    if old != p && h.alive.data[old] && i64::from(h.group.data[old]) == gid && h.action.data[old] == decide::A_STAY {
        h.action.data[old] = decide::A_FOLLOW;
    }
}

// ------------------------------------------------------------------ rivals and challenges

/// `Rule._rival`: the most respected ambitious member makes a play when the leader looks weak.
fn rival(r: &mut Run, w: &mut World, g: &mut Generator, a: &Room, l: usize, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let cand: Vec<usize> = {
        let h = &r.snap.sim.H;
        let ambition = kf(r, "rule.ambition_leadership")?;
        a.adults
            .iter()
            .copied()
            .filter(|&m| {
                m != l
                    && h.hh.data[m] != h.hh.data[l]
                    && h.age.data[m] >= 18
                    && (f1(&h.leadership, m) >= ambition || (f1(&h.nerve, m) >= 6.0 && f1(&h.violence, m) >= 5.0))
            })
            .collect()
    };
    if a.adults.len() < kf(r, "rule.challenge_min_adults")? as usize || cand.is_empty() {
        grp_mut(r, w, a.gid).rival = -1;
        return Ok(());
    }
    let mut pull = vec![];
    for &m in &cand {
        pull.push((m, standing(r, m, &a.judges)? + 0.3 * f1(&r.snap.sim.H.leadership, m)));
    }
    let mut rv = first_max(&pull);
    let of = |m: usize| pull.iter().find(|x| x.0 == m).map(|x| x.1);
    let gr = grp(r, w, a.gid).unwrap();
    if let Some(cur) = of(gr.rival.max(0) as usize).filter(|_| gr.rival >= 0) {
        if of(rv).unwrap() < cur + 1.0 {
            rv = gr.rival as usize; // a rival already at work keeps at it
        }
    }
    let others: Vec<usize> = a.judges.iter().copied().filter(|&m| m != l).collect();
    let weak = {
        let h = &r.snap.sim.H;
        f1(&h.nerve, l) < 5.0
            || f1(&h.leadership, l) < 5.0
            || gr.shaken_until > tick
            || gr.ration < 1.0
            || a.support < 3.5
    };
    if tick - gr.created < kf(r, "rule.court_min_days")? as i64 * tpd {
        return Ok(()); // nobody makes a play in the first days
    }
    if !weak && a.support >= 5.0 {
        grp_mut(r, w, a.gid).rival = -1;
        return Ok(());
    }
    if gr.rival != rv as i64 {
        let h = &r.snap.sim.H;
        let how = if h.food.data[rv] >= 3.0 && gr.ration < 1.0 {
            "shares food"
        } else if f1(&h.compassion, rv) >= 6.0 {
            "looks out for people"
        } else {
            "promises things will be different"
        };
        let gr = grp_mut(r, w, a.gid);
        gr.rival = rv as i64;
        gr.court_tick = tick;
        gr.court_how = how.into();
        gr.court_logged = false;
    }
    // news once the rival has a following worth the name
    let backing = standing(r, rv, &others)?;
    let how = grp(r, w, a.gid).unwrap().court_how.clone();
    if !grp(r, w, a.gid).unwrap().court_logged && backing >= a.support - 0.5 {
        let relog = kf(r, "rule.court_relog_days")? as i64 * tpd;
        let key = (rv as i64, l as i64);
        let gr = grp_mut(r, w, a.gid);
        gr.court_logged = true;
        let c = &mut gr.courted.get_or_insert_with(|| crate::state::codec::Dict(vec![])).0;
        let last = c.iter().find(|x| x.0 == key).map_or(-1_000_000_000, |x| x.1);
        match c.iter_mut().find(|x| x.0 == key) {
            Some(x) => x.1 = tick,
            None => c.push((key, tick)),
        }
        if tick - last > relog {
            r.log(
                Ev::new("courting")
                    .i("g", a.gid)
                    .i("a", rv as i64)
                    .i("b", l as i64)
                    .i("bld", a.b)
                    .s("how", &how)
                    .f("support", a.support)
                    .f("rival", backing),
            );
        }
    }
    // winning people over, a few a day
    let mut pool = vec![];
    for &m in &a.adults {
        if m != l && m != rv && trust_now(r, m, l)? < 6.5 {
            pool.push(m);
        }
    }
    let gain = kf(r, "rule.court_trust")?;
    for m in sample(g, &pool, kf(r, "rule.court_per_day")? as usize)? {
        let (by, why) = if how == "shares food" && r.snap.sim.H.food.data[rv] >= 1.5 {
            r.snap.sim.H.food.data[rv] -= 1.0;
            r.snap.sim.H.food.data[m] += 1.0;
            (gain * 1.5, "shared food with us")
        } else if how == "looks out for people" {
            (gain, "looked out for us")
        } else {
            (gain * 0.8, "promised things would change")
        };
        trust_adjust(r, m as i64, rv as i64, by, why)?;
    }
    // a challenge, once more of them trust the rival than the leader
    let gr = grp(r, w, a.gid).unwrap();
    if tick - gr.court_tick < kf(r, "rule.court_days")? as i64 * tpd
        || tick - gr.challenge_tick < kf(r, "rule.challenge_gap_days")? as i64 * tpd
    {
        return Ok(());
    }
    let backing = standing(r, rv, &others)?;
    if backing < a.support + kf(r, "rule.challenge_margin")? || g.random() >= kf(r, "rule.challenge_prob")? {
        return Ok(());
    }
    t.challenges += 1;
    challenge(r, w, g, a, l, rv, backing)
}

/// `Rule.challenge`: a backdown, an exile, a coup, a split, or a killing.
fn challenge(r: &mut Run, w: &mut World, g: &mut Generator, a: &Room, l: usize, rv: usize, backing: f64) -> Result<()> {
    let tick = r.snap.sim.tick;
    let gid = a.gid;
    let fear = grp(r, w, gid).unwrap().style == "fear";
    {
        let gr = grp_mut(r, w, gid);
        gr.challenge_tick = tick;
        gr.rival = -1;
    }
    let force = |r: &Run, p: usize| 0.25 * f1(&r.snap.sim.H.nerve, p) + 0.15 * f1(&r.snap.sim.H.violence, p);
    let sl = a.support + force(r, l) + if fear { 1.5 } else { 0.0 } + g.normal(0.0, 1.0)?;
    let sr = backing + force(r, rv) + g.normal(0.0, 1.0)?;
    let (won, lost) = if sr > sl { (rv, l) } else { (l, rv) };
    let hot = f1(&r.snap.sim.H.violence, l).max(f1(&r.snap.sim.H.violence, rv));
    let violent = hot >= kf(r, "rule.kill_violence")? && g.random() < kf(r, "rule.kill_prob")?;
    let (mut loyal_l, mut loyal_r) = (vec![], vec![]);
    for &m in &a.adults {
        if m == l || m == rv {
            continue;
        }
        let (tl, tr) = (trust_now(r, m, l)?, trust_now(r, m, rv)?);
        if tl > tr + 0.5 {
            loyal_l.push(m);
        } else if tr > tl + 0.5 {
            loyal_r.push(m);
        }
    }
    let ev = |outcome: &str| {
        Ev::new("challenge")
            .s("outcome", outcome)
            .i("g", gid)
            .i("a", rv as i64)
            .i("b", l as i64)
            .i("bld", a.b)
            .f("support", a.support)
            .f("rival", backing)
            .i("n", a.adults.len() as i64)
    };
    if violent {
        r.log(ev(if won == rv { "killed_leader" } else { "killed_rival" }));
        let mut c = Ctx::new(r)?;
        c.w = Some(std::mem::take(w));
        r.hush_leaders = true;
        let res = fight_it_out(r, g, &mut c, won, lost, a.b);
        r.hush_leaders = false;
        *w = c.w.take().unwrap_or_default();
        res?;
        if grp(r, w, gid).is_none() {
            return Ok(());
        }
        if r.snap.sim.H.alive.data[won] && i64::from(r.snap.sim.H.group.data[won]) == gid {
            lead(r, w, gid, won);
        }
        let gr = grp_mut(r, w, gid);
        gr.style = "fear".into();
        gr.style_tick = tick;
        let (sore, why) =
            if won == rv { (&loyal_l, "killed our leader") } else { (&loyal_r, "killed the one who stood up") };
        for &m in sore {
            trust_adjust(r, m as i64, won as i64, -2.5, why)?;
        }
        for &m in &a.adults {
            let h = &r.snap.sim.H;
            if m != l && m != rv && h.alive.data[m] && f1(&h.compassion, m) >= 6.5 {
                trust_adjust(r, m as i64, won as i64, -1.0, "the killing")?;
            }
        }
        return Ok(());
    }
    let leaves = kf(r, "rule.loser_leaves_prob")?;
    if won == rv {
        r.log(ev("coup"));
        lead(r, w, gid, rv);
        grp_mut(r, w, gid).style_tick = tick;
        trust_adjust(r, l as i64, rv as i64, -3.0, "took the group from me")?;
        for &m in &loyal_r {
            trust_adjust(r, m as i64, rv as i64, 0.3, "stood up to them")?;
        }
        if loyal_l.len() >= 2 && g.random() < leaves {
            break_away(r, w, g, gid, rv, l, a.b, &loyal_l, "coup")?;
        }
        return Ok(());
    }
    // the leader holds on
    trust_adjust(r, l as i64, rv as i64, -1.5, "challenged me")?;
    if loyal_r.len() >= 2 && g.random() < leaves {
        r.log(ev("split"));
        return break_away(r, w, g, gid, l, rv, a.b, &loyal_r, "challenge");
    }
    if fear && r.snap.sim.H.hh.data[rv] != r.snap.sim.H.hh.data[l] {
        r.log(ev("exiled"));
        scarcity::cast_out(r, w, g, gid, l, a.b, &[rv], "challenge")?;
        for &m in &loyal_r {
            trust_adjust(r, m as i64, l as i64, -1.0, "threw them out")?;
        }
        return Ok(());
    }
    r.log(ev("backdown"));
    trust_adjust(r, rv as i64, l as i64, -1.0, "made me back down")?;
    for &m in &a.adults {
        if m != l && m != rv {
            trust_adjust(r, m as i64, rv as i64, -0.4, "backed down")?;
            trust_adjust(r, m as i64, l as i64, 0.3, "held on")?;
        }
    }
    Ok(())
}

/// It was a fight before it was a killing: the loser marks the winner first.
fn fight_it_out(r: &mut Run, g: &mut Generator, c: &mut Ctx, won: usize, lost: usize, b: i64) -> Result<()> {
    let armed = |r: &Run, p: usize| r.snap.sim.H.gun.data[p] > 0 && r.snap.sim.H.ammo.data[p] > 0;
    let mut shots = armed(r, lost);
    gunfight::exchange(r, g, c, lost, won, 2, 2.0, false)?;
    if armed(r, won) {
        r.snap.sim.H.ammo.data[won] -= 1;
        encounter::fired(r, "people", 1);
        shots = true;
    }
    if shots {
        let wb = &r.snap.sim.world.b;
        let (x, y) = (f64::from(wb.x.data[b as usize]), f64::from(wb.y.data[b as usize]));
        encounter::gunshot(r, x, y, b, won as i64)?;
    }
    outcome::kill(r, g, &mut c.w, lost, D_HUMAN, -1)?;
    Ok(())
}

/// `Rule.break_away`: `goes` leaves with the members who'd rather follow them, and their
/// families.
#[allow(clippy::too_many_arguments)]
fn break_away(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    gid: i64,
    keeps: usize,
    goes: usize,
    b: i64,
    followers: &[usize],
    why: &str,
) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    let members = alive_members(r, gr);
    let here: Vec<usize> = members.iter().copied().filter(|&m| at(r, m, b)).collect();
    let hh = &r.snap.sim.H.hh.data;
    let hhs: Vec<i32> = followers.iter().chain([&goes]).map(|&m| hh[m]).filter(|&x| x != hh[keeps]).collect();
    let mut faction: Vec<usize> = here.iter().copied().filter(|&m| hhs.contains(&hh[m]) && m != keeps).collect();
    if !faction.contains(&goes) {
        faction.push(goes);
    }
    if faction.len() < 2 || faction.len() >= here.len() {
        return Ok(());
    }
    let days = food_days(r, &members, b);
    let mut trust = 0.0;
    for &m in followers {
        trust += trust_now(r, m, keeps)?;
    }
    trust /= followers.len().max(1) as f64;
    scarcity::do_split(r, w, g, gid, keeps, goes, b, &here, &faction, days, trust, why)
}

// ------------------------------------------------------------------ council votes

/// What a vote is about: `what` in the log, the person or the place in question.
pub(crate) struct Motion<'a> {
    pub what: &'a str,
    pub about: i64,
    pub target: i64,
}

/// `Rule.vote`: the members present vote, weighted by how the others regard them.
pub(crate) fn vote(
    r: &mut Run,
    w: &World,
    g: &mut Generator,
    gid: i64,
    m: Motion,
    lean: impl Fn(&Run, usize) -> f64,
) -> Result<bool> {
    let gr = grp(r, w, gid).unwrap();
    let (b, leader) = (place(r, gr), gr.leader);
    let adults = if b >= 0 { adults(r, gr, b) } else { vec![] };
    if adults.len() < 3 {
        return Ok(true);
    }
    let voters = sample(g, &adults, 15)?;
    let judges = sample(g, &adults, 12)?;
    let (mut yes, mut no, mut wy, mut wn) = (0, 0, 0.0, 0.0);
    for v in voters {
        let weight = standing(r, v, &judges)?.max(0.5);
        if g.random() < lean(r, v).clamp(0.05, 0.95) {
            yes += 1;
            wy += weight;
        } else {
            no += 1;
            wn += weight;
        }
    }
    let passed = wy > wn;
    let mut ev = Ev::new("vote").i("g", gid).i("a", leader);
    if m.about >= 0 {
        ev = ev.i("b", m.about);
    }
    ev = ev.i("bld", b).s("what", m.what);
    if m.target >= 0 {
        ev = ev.i("to", m.target);
    }
    r.log(ev.i("yes", yes).i("no", no).raw("passed", passed.to_string()));
    Ok(passed)
}

// ------------------------------------------------------------------ succession

/// `Rule.succession`: the leader is gone for good. With two near-equal heirs, the group takes
/// sides. Who leads now, and whether it was said.
pub(crate) fn succession(
    r: &mut Run,
    w: &World,
    g: &mut Generator,
    gid: i64,
    old: usize,
    scores: &[(usize, f64)],
    new: usize,
) -> Result<(usize, bool)> {
    let kind = &grp(r, w, gid).unwrap().kind;
    if !on(r) || (kind != "enclave" && kind != "band") {
        return Ok((new, false));
    }
    let mut ranked: Vec<(usize, f64)> =
        scores.iter().copied().filter(|&(m, _)| r.snap.sim.H.age.data[m] >= 16).collect();
    if ranked.len() < kf(r, "rule.succession_min_adults")? as usize {
        return Ok((new, false));
    }
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap()); // stable
    let ((a, sa), (b, sb)) = (ranked[0], ranked[1]);
    if r.snap.sim.H.hh.data[a] == r.snap.sim.H.hh.data[b] || sa - sb > kf(r, "rule.succession_gap")? {
        return Ok((new, false));
    }
    let rest: Vec<usize> = ranked[2..].iter().map(|x| x.0).collect();
    let (mut for_a, mut for_b) = (vec![], vec![]);
    for m in sample(g, &rest, 20)? {
        let (ta, tb) = (trust_now(r, m, a)?, trust_now(r, m, b)?);
        if ta > tb + 0.3 {
            for_a.push(m);
        } else if tb > ta + 0.3 {
            for_b.push(m);
        }
    }
    let lead = &r.snap.sim.H.leadership;
    let wa = for_a.len() as f64 + 0.3 * f1(lead, a) + g.normal(0.0, 1.0)?;
    let wb = for_b.len() as f64 + 0.3 * f1(lead, b) + g.normal(0.0, 1.0)?;
    if for_a.len().min(for_b.len()) < kf(r, "rule.succession_min_backers")? as usize {
        return Ok((new, false)); // one of them plainly has the room: no contest
    }
    let (win, lose, backed, against) = if wa >= wb { (a, b, for_a, for_b) } else { (b, a, for_b, for_a) };
    let why = if r.snap.sim.H.alive.data[old] { "gone" } else { "died" };
    r.log(
        Ev::new("succession")
            .i("g", gid)
            .i("a", win as i64)
            .i("b", lose as i64)
            .i("old", old as i64)
            .s("why", why)
            .i("backed", backed.len() as i64)
            .i("against", against.len() as i64),
    );
    trust_adjust(r, lose as i64, win as i64, -1.0, "took the leader's place")?;
    if against.len() >= 2 {
        let tick = r.snap.sim.tick;
        grp_mut(r, w, gid).pending_split =
            Some((lose as i64, win as i64, against.iter().map(|&m| m as i64).collect(), tick));
    }
    Ok((win, true))
}

/// `Rule._after_succession`: the loser may leave with their backers.
fn after_succession(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, t: &mut Tally) -> Result<()> {
    let Some((lose, win, backers, _)) = grp_mut(r, w, gid).pending_split.take() else { return Ok(()) };
    let gr = grp(r, w, gid).unwrap();
    let mine =
        |r: &Run, m: i64| r.snap.sim.H.alive.data[m as usize] && i64::from(r.snap.sim.H.group.data[m as usize]) == gid;
    let b = place(r, gr);
    if gr.leader != win || !mine(r, lose) || b < 0 || !at(r, lose as usize, b) {
        return Ok(());
    }
    if g.random() < kf(r, "rule.loser_leaves_prob")? {
        let backers: Vec<usize> = backers.into_iter().filter(|&m| mine(r, m)).map(|m| m as usize).collect();
        break_away(r, w, g, gid, win as usize, lose as usize, b, &backers, "succession")?;
        t.after_succession += 1;
    }
    Ok(())
}

// ------------------------------------------------------------------ the leader out on a raid

/// `Rule.came_home`: the leader who led the party out leads again; if they didn't come back,
/// someone else does. (Python also hands the enclave to whoever led a party its leader stayed
/// home from; here the leader who stayed is still the leader.)
pub(crate) fn came_home(r: &mut Run, w: &mut World, g: &mut Generator, parent: i64) -> Result<()> {
    let a = std::mem::replace(&mut grp_mut(r, w, parent).away_leader, -1);
    if a < 0 {
        return Ok(());
    }
    let h = &r.snap.sim.H;
    if h.alive.data[a as usize] && i64::from(h.group.data[a as usize]) == parent {
        lead(r, w, parent, a as usize);
        return Ok(());
    }
    successor(r, w, g, parent, a as usize)
}

/// `Rule._still_away`: the leader's party never came home as a party (it scattered, or fell
/// apart).
fn still_away(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64) -> Result<()> {
    let out = |x: &Group| x.kind == "raid" && x.parent == gid && super::raids::is_out(x);
    if r.snap.sim.social.groups.0.iter().any(|(_, x)| out(x)) {
        return Ok(());
    }
    came_home(r, w, g, gid)
}

/// `Rule._successor`
fn successor(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, a: usize) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    let acting = gr.leader;
    let alive: Vec<usize> = alive_members(r, gr).into_iter().filter(|&m| !r.snap.sim.H.dependent.data[m]).collect();
    if alive.is_empty() {
        return Ok(());
    }
    let judges = &alive[..alive.len().min(20)];
    let mut scores = vec![];
    for &m in &alive {
        let st = standing(r, m, judges)?;
        let h = &r.snap.sim.H;
        scores.push((m, f1(&h.leadership, m) + 0.5 * f1(&h.nerve, m) + 0.3 * st - decide::youth(h.age.data[m])));
    }
    decide::first_in_line(&r.snap.sim.H, &mut scores);
    let best = first_max(&scores);
    let (new, said) = succession(r, w, g, gid, a, &scores, best)?;
    lead(r, w, gid, new);
    if !said {
        let why = if r.snap.sim.H.alive.data[a] { "never came back" } else { "died on the raid" };
        let mut ev = Ev::new("new_leader").i("g", gid).i("a", new as i64).i("old", a as i64).s("why", why);
        if acting != new as i64 {
            ev = ev.i("acting", acting);
        }
        r.log(ev);
    }
    Ok(())
}

/// `Rule._gone_too_long`: an enclave's leader who hasn't been home for days (and isn't on a
/// raid) is replaced.
fn gone_too_long(r: &mut Run, w: &mut World, gid: i64) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let gr = grp(r, w, gid).unwrap();
    let (l, since) = (gr.leader as usize, gr.leader_out_since);
    if !r.snap.sim.H.alive.data[l] || at(r, l, gr.base_b) {
        grp_mut(r, w, gid).leader_out_since = -1;
        return Ok(false);
    }
    if since < 0 {
        grp_mut(r, w, gid).leader_out_since = tick;
        return Ok(false);
    }
    if tick - since < kf(r, "rule.away_days")? as i64 * r.snap.sim.ticks_per_day {
        return Ok(false);
    }
    grp_mut(r, w, gid).leader_out_since = -1;
    r.hush_leaders = true;
    let res = decide::leave_group(r, w, l, true, "");
    r.hush_leaders = false;
    res?;
    if let Some(gr) = grp(r, w, gid).filter(|x| x.leader != l as i64) {
        let new = gr.leader;
        r.log(Ev::new("new_leader").i("g", gid).i("a", new).i("old", l as i64).s("why", "stayed away"));
    }
    Ok(true)
}
