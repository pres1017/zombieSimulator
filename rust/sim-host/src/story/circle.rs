//! Who the people around somebody are to them: family, those from the same work or school, and those
//! they met since it began, with how. The same of a crowd of the undead: what they had in common.

use super::*;

/// Of those one works or goes to school with, so many are named.
const NEAREST: usize = 5;
/// Of any other kind.
const MOST_OF_A_KIND: usize = 24;

/// Where they work or go to school, if they go anywhere for it.
fn ground(f: &Facts, q: i64) -> Option<i64> {
    let k = q as usize;
    let goes = f.job[k] > 1 && f.work[k] >= 0 && f.work[k] != f.home[k];
    goes.then(|| f.work[k].into())
}

fn job(f: &Facts, q: i64) -> &'static str {
    let k = q as usize;
    if f.age[k] < 5 {
        return "small child";
    }
    match JOBS.get(f.job[k] as usize).copied().unwrap_or("") {
        "unemployed" => "no work",
        x => x,
    }
}

fn a(what: &str) -> String {
    format!("{} {what}", if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" })
}

/// "store clerk from Dalby".
fn once(f: &Facts, q: i64) -> String {
    let home = f.home[q as usize] as usize;
    match (f.b_x.get(home), f.b_y.get(home)) {
        (Some(&x), Some(&y)) if f.job[q as usize] == 0 => format!("no work, from {}", f.place(x.into(), y.into())),
        (Some(&x), Some(&y)) => format!("{} from {}", job(f, q), f.place(x.into(), y.into())),
        _ => job(f, q).into(),
    }
}

/// "day 0, 23:05".
fn on(f: &Facts, t: i64) -> String {
    let c = clock(f, t);
    format!("{}{}", c[..1].to_lowercase(), &c[1..])
}

/// "none of three alive".
fn alive(n: usize, all: usize) -> String {
    let word = |n: usize| count(n as i64, "", "").trim().to_string();
    match n {
        _ if all == 1 => if n == 1 { "alive" } else { "dead" }.into(),
        0 => format!("none of {} alive", word(all)),
        n if n == all => {
            if all == 2 {
                "both alive".into()
            } else {
                format!("all {} alive", word(all))
            }
        }
        n => format!("{} of {} alive", word(n), word(all)),
    }
}

/// What brought two people together who had nothing to do with one another before: in full, and in a
/// word or two to stand under a face.
#[derive(Default)]
pub(super) struct Met {
    pub full: String,
    pub short: String,
    /// It was something one of them did, and not only that they were in one place.
    pub deed: bool,
}

impl Teller<'_> {
    /// How the one it tells of came to be with `q`, from what the record has of the two.
    pub(super) fn met(&self, q: i64, own: &[Event]) -> Result<Met> {
        let (f, p) = (self.f, self.p);
        let (she, her, he, him) = (upper(self.she(p).into()), self.her(p), self.she(q), self.her(q));
        let both = |e: &&Event| match e.kind.as_str() {
            "group_formed" => list(e, "members").contains(&q) && list(e, "members").contains(&p),
            "group_join" => {
                (deed(e, "a"), deed(e, "leader")) == (Some(p), Some(q))
                    || (deed(e, "a"), deed(e, "leader")) == (Some(q), Some(p))
            }
            _ => {
                (deed(e, "a"), deed(e, "b")) == (Some(p), Some(q)) || (deed(e, "a"), deed(e, "b")) == (Some(q), Some(p))
            }
        };
        let first = |kind: &str| own.iter().filter(both).find(|e| e.kind == kind);
        let theirs = |e: &Event| deed(e, "a") == Some(q);
        let said = |full: String, short: &str, e: &Event| Met {
            full: format!("{full} on {}", on(f, e.t)),
            short: short.to_string(),
            deed: true,
        };
        if let Some(e) = first("took_in") {
            return Ok(match theirs(e) {
                true => said(format!("Took {her} in"), &format!("took {her} in"), e),
                false => said(format!("{she} took {him} in"), "taken in", e),
            });
        }
        if let Some(e) = first("led_out") {
            return Ok(match theirs(e) {
                true => said(format!("Led {her} out"), &format!("led {her} out"), e),
                false => said(format!("{she} led {him} out"), "led out", e),
            });
        }
        if let Some(e) = first("found_child") {
            return Ok(match theirs(e) {
                true => said(format!("Found {her}"), &format!("found {her}"), e),
                false => said(format!("{she} found {him}"), "found", e),
            });
        }
        if let Some(e) = first("group_join") {
            return Ok(match theirs(e) {
                true => said(format!("Joined {} group", self.hers(p)), "same group", e),
                false => said(format!("{she} joined {} group", self.hers(q)), "same group", e),
            });
        }
        if let Some(e) = first("group_formed") {
            let whose = match deed(e, "a") {
                Some(a) if a == p => format!("{she} led the group {he} was in"),
                Some(a) if a == q => format!("Led the group {} was in", self.she(p)),
                _ => "In one group since it formed".into(),
            };
            return Ok(said(whose, "same group", e));
        }
        if let Some(e) = first("treated") {
            return Ok(match theirs(e) {
                true => said(format!("Treated {} wounds", self.hers(p)), &format!("treated {her}"), e),
                false => said(format!("{she} treated {} wounds", self.hers(q)), "treated", e),
            });
        }
        // nothing but that they were in one place for a while
        let long = |w: &&(i64, Option<i64>)| w.1.unwrap_or(self.v.tick()) - w.0 >= SHORT;
        let Some(&(t, _)) = self.v.together(p, q, 0)?.iter().find(long) else {
            return Ok(Met::default());
        };
        let at =
            self.v.then(t + 1).standing(p)?.map_or(String::new(), |s| format!(", {}", plain(&self.place(s.place))));
        let day = on(f, t).split_once(',').map_or(String::new(), |x| x.0.to_string());
        Ok(Met { full: format!("First together on {}{at}", on(f, t)), short: format!("met {day}"), deed: false })
    }

    /// Who somebody is that works, or goes to school, where the one it tells of does.
    fn colleague(&self, q: i64) -> (String, String) {
        let (f, p) = (self.f, self.p);
        let same = f.job[p as usize] == f.job[q as usize];
        let (of, her) = (f.age[p as usize] - f.age[q as usize], self.her(p));
        match f.job[q as usize] {
            2 if same && of.abs() <= 1 => (format!("In {} year at school", self.hers(p)), "schoolmate".into()),
            2 if same => (format!("A student, like {her}"), "schoolmate".into()),
            2 => ("A student there".into(), "student".into()),
            _ if same => (format!("{}, like {her}", upper(a(job(f, q)))), "coworker".into()),
            _ if f.job[p as usize] == 2 => (format!("{} there", upper(a(job(f, q)))), job(f, q).into()),
            _ => (format!("{} there", upper(a(job(f, q)))), "coworker".into()),
        }
    }

    /// Who `q` is to the one it tells of, in a word or two, to stand under a face.
    pub(super) fn is_to(&self, q: i64, own: &[Event]) -> Result<String> {
        if q == self.p {
            return Ok(String::new());
        }
        if let Some(tie) = self.tie(self.p, q) {
            return Ok(tie.split_once(' ').map_or(String::new(), |x| x.1.into()));
        }
        if self.f.hh[q as usize] == self.f.hh[self.p as usize] {
            return Ok("same home".into());
        }
        if ground(self.f, q).is_some() && ground(self.f, q) == ground(self.f, self.p) {
            return Ok(self.colleague(q).1);
        }
        Ok(self.met(q, own)?.short)
    }

    /// How `q` is, seen from the one it tells of: a word for the color, and what to say.
    fn status(&self, q: i64, s: &Standing) -> Result<(&'static str, String)> {
        let now = self.v.tick();
        if let Some(r) = risen(&self.v, q)? {
            let what = r.variant.map_or("undead".into(), |k| format!("undead {k}"));
            return Ok(("turned", format!("{what} since {}", brief(self.f, r.up, now))));
        }
        let (how, note) = fares(self, q, s, s.knows_bitten)?;
        let of = self.v.standing(self.p)?.filter(|m| m.alive && !m.gone);
        Ok(match how {
            "gone" => (how, "left the county".into()),
            "well" if note.is_empty() && of.as_ref().is_some_and(|m| m.aware) => {
                (how, format!("with {}", self.her(self.p)))
            }
            "well" if note.is_empty() && of.is_none() => (how, "alive".into()),
            "apart" => (how, format!("apart from {}", self.her(self.p))),
            _ => (how, note),
        })
    }
}

/// The answer to `{"do":"circle"}`: everybody somebody has to do with, by what they are to them.
pub fn circle(v: View, p: i64, dev: bool) -> Result<Value> {
    let t = whole(v, p, dev)?;
    let f = t.f;
    let own = v.about(What::Person, p, 0)?;
    let company = company(v, p)?;
    let near: Vec<i64> = t.kin.iter().map(|k| k.0).collect();
    let row = |q: i64, is: String, close: bool| -> Result<Option<Value>> {
        let Some(s) = v.standing(q)? else { return Ok(None) };
        let (how, status) = t.status(q, &s)?;
        let here = v.standing(p)?.is_some_and(|m| m.alive);
        let unknown = close && here && !s.alive && !v.news_of(q)?.iter().any(|l| i64::from(l.who) == p);
        Ok(Some(
            json!({"id": q, "looks": looks(f, q), "name": f.person(q), "age": f.age[q as usize], "is": is, "how": how,
                       "variant": risen(&v, q)?.and_then(|r| r.variant), "status": status, "unknown": unknown.then(|| format!("{} does not know", upper(t.she(p).into())))}),
        ))
    };
    let mut groups = vec![];
    let mut put = |kind: &str, head: &str, note: String, of: Vec<Option<Value>>, more: usize| {
        let of: Vec<Value> = of.into_iter().flatten().collect();
        if !of.is_empty() {
            groups.push(json!({"kind": kind, "head": head, "note": note, "rows": of, "more": more}));
        }
    };
    // family, wherever they live, and who shares the home
    let is = |q: i64| match t.tie(p, q) {
        Some(tie) if f.hh[q as usize] == f.hh[p as usize] => upper(tie),
        Some(tie) => format!("{}, lives in another home", upper(tie)),
        None => format!("Shares {} home", t.hers(p)),
    };
    let (kin, home): (Vec<i64>, Vec<i64>) =
        near.iter().partition(|&&q| t.tie(p, q).is_some_and(|tie| !tie.ends_with(" housemate")));
    for (kind, head, of) in [("family", "Family", &kin), ("home", "In the same home", &home)] {
        let living = of.iter().filter(|&&q| v.standing(q).ok().flatten().is_some_and(|s| s.alive)).count();
        let rows: Result<Vec<_>> = of.iter().take(MOST_OF_A_KIND).map(|&q| row(q, is(q), true)).collect();
        put(kind, head, alive(living, of.len().max(1)), rows?, of.len().saturating_sub(MOST_OF_A_KIND));
    }
    // from work or school: those they went through it with, then those most like them
    let mut there = vec![];
    if let Some(b) = ground(f, p) {
        there = (0..f.people() as i64).filter(|&q| q != p && ground(f, q) == Some(b) && !near.contains(&q)).collect();
        let long = |q: i64| company.iter().find(|c| c.0 == q).map_or(0, |c| c.1);
        there.sort_by_key(|&q| {
            let k = q as usize;
            (-long(q), f.job[k] != f.job[p as usize], (f.age[k] - f.age[p as usize]).abs(), q)
        });
        let rows: Result<Vec<_>> = there
            .iter()
            .take(NEAREST)
            .map(|&q| {
                // (that they were at work together goes without saying: only what they did for one another)
                let since = if long(q) >= SHORT { t.met(q, &own)? } else { Met::default() };
                let since = if since.deed { since.full } else { String::new() };
                let is = t.colleague(q).0;
                row(q, if since.is_empty() { is } else { format!("{is}. {since}") }, long(q) > 0)
            })
            .collect();
        let head = if f.job[p as usize] == 2 { "From school" } else { "From work" };
        put("work", head, f.building(b), rows?, there.len().saturating_sub(NEAREST));
    }
    // met since: how, and when
    let met: Vec<i64> = company.iter().map(|c| c.0).filter(|q| !there.contains(q)).collect();
    let rows: Result<Vec<_>> = met.iter().take(MOST_OF_A_KIND).map(|&q| row(q, t.met(q, &own)?.full, true)).collect();
    put("met", "Met since it began", String::new(), rows?, met.len().saturating_sub(MOST_OF_A_KIND));
    Ok(json!({"kind": "circle", "id": p, "title": format!("{}'s people", f.person(p)), "groups": groups,
              "sub": once(f, p), "state": plain(&state(&t)?), "tick": v.tick(), "clock": clock(f, v.tick())}))
}

/// What some of a crowd had in common before: `(heading, a word on it, which of them, what each was)`.
type Bond = (String, &'static str, Vec<(usize, String)>);

/// By what a crowd belongs together. `of`: who each was, and the building they got up in.
pub(super) fn bonds(v: View, of: &[(Option<i64>, Option<i64>)]) -> Vec<Bond> {
    let f = v.facts();
    let mut left: Vec<usize> = (0..of.len()).filter(|&k| of[k].0.is_some()).collect();
    let mut out: Vec<Bond> = vec![];
    // families, also those who lived apart
    let mut families: Vec<Vec<usize>> = vec![];
    for &k in &left {
        let near: Vec<i64> = f.close_to(of[k].0.unwrap_or(-1)).into_iter().map(|x| x.0).collect();
        let (mut mine, rest): (Vec<_>, Vec<_>) =
            families.into_iter().partition(|g| g.iter().any(|&j| near.contains(&of[j].0.unwrap_or(-1))));
        let mut whole: Vec<usize> = mine.drain(..).flatten().collect();
        whole.push(k);
        families = rest;
        families.push(whole);
    }
    families.retain(|g| g.len() > 1);
    families.sort_by_key(|g| (std::cmp::Reverse(g.len()), g[0]));
    for mut g in families {
        let who = |k: usize| of[k].0.unwrap_or(-1);
        g.sort_by_key(|&k| std::cmp::Reverse(f.age[who(k) as usize]));
        let head = who(g[0]);
        let tell = Teller::silent(v, head);
        let first = f.person(head).split(' ').next().unwrap_or_default().to_string();
        let rows = g.iter().map(|&k| {
            let tie = tell.tie(head, who(k)).and_then(|x| x.split_once(' ').map(|y| format!("{first}'s {}", y.1)));
            (k, tie.unwrap_or_else(|| job(f, who(k)).to_string()))
        });
        left.retain(|k| !g.contains(k));
        out.push((family_name(f, f.hh[head as usize]), "family", rows.collect()));
    }
    // the same work or school, then where they got up together
    let mut by: [BTreeMap<i64, Vec<usize>>; 2] = Default::default();
    for &k in &left {
        if let Some(b) = of[k].0.and_then(|p| ground(f, p)) {
            by[0].entry(b).or_default().push(k);
        }
    }
    by[0].retain(|_, g| g.len() > 1);
    left.retain(|k| !by[0].values().any(|g| g.contains(k)));
    for &k in &left {
        if let Some(b) = of[k].1 {
            by[1].entry(b).or_default().push(k);
        }
    }
    by[1].retain(|_, g| g.len() > 1);
    left.retain(|k| !by[1].values().any(|g| g.contains(k)));
    for (n, all) in by.into_iter().enumerate() {
        let mut all: Vec<_> = all.into_iter().collect();
        all.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
        for (b, g) in all {
            let was =
                |k: usize| of[k].0.map_or(String::new(), |p| if n == 0 { a(job(f, p)) + " there" } else { once(f, p) });
            let head = if n == 0 { format!("From {}", f.building(b)) } else { format!("Got up at {}", f.building(b)) };
            out.push((head, if n == 0 { "work" } else { "place" }, g.into_iter().map(|k| (k, was(k))).collect()));
        }
    }
    if !left.is_empty() {
        let head = if out.is_empty() { "Nothing in common before" } else { "Nothing in common with the rest" };
        out.push((
            head.into(),
            "none",
            left.iter().map(|&k| (k, of[k].0.map_or(String::new(), |p| once(f, p)))).collect(),
        ));
    }
    let nobody: Vec<_> = (0..of.len()).filter(|&k| of[k].0.is_none()).map(|k| (k, String::new())).collect();
    if !nobody.is_empty() {
        out.push(("Nobody knows who they were".into(), "none", nobody));
    }
    out
}
