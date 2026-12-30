//! What has happened since some moment: to the people and the places somebody keeps an eye on, and to the
//! county. For what was missed while one looked elsewhere, and for being told at once.

use sim_core::history::record::{house, state, Frame, Row, CELL_M};

use super::*;

/// The county's news, the newest.
const NEWS: usize = 40;
/// What is told of a place, the newest.
const OF_A_PLACE: usize = 12;

/// Something somebody keeps an eye on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kept {
    Person(i64),
    Building(i64),
    /// A town: its number, its name is the map's to say.
    Town(usize, Area),
}

/// How many of whom there are in one place.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct There {
    living: usize,
    undead: usize,
    dark: bool,
    broken: bool,
}

fn within(f: &Facts, a: Area, r: &Row) -> bool {
    let (x, y) = match usize::try_from(r.at) {
        Ok(b) => (f64::from(f.b_x[b]), f64::from(f.b_y[b])),
        _ => ((f64::from(r.x) + 0.5) * CELL_M, (f64::from(r.y) + 0.5) * CELL_M),
    };
    (x - a.x).hypot(y - a.y) <= a.r
}

fn there(f: &Facts, fr: &Frame, k: &Kept) -> There {
    let here = |r: &&Row| {
        r.s & (state::DEAD | state::GONE) == 0
            && match k {
                Kept::Building(b) => i64::from(r.at) == *b,
                Kept::Town(_, a) => within(f, *a, r),
                Kept::Person(_) => false,
            }
    };
    let how = match k {
        Kept::Building(b) => fr.houses[*b as usize],
        _ => house::POWER,
    };
    There {
        living: fr.people.iter().filter(here).count(),
        undead: fr.undead.iter().filter(here).count(),
        dark: how & (house::POWER | house::GENERATOR) == 0,
        broken: how & house::BREACHED != 0,
    }
}

/// "the Osters' house in Ashford", for a home of one family; else what the building is called.
fn called(f: &Facts, b: i64) -> String {
    let name = f.building(b);
    let mut of = f.members.iter().filter(|m| m.first().is_some_and(|&p| i64::from(f.home[p as usize]) == b));
    match (of.next(), of.next(), name.strip_prefix("a ")) {
        (Some(m), None, Some(what)) if name.starts_with("a house") => {
            let who = family_name(f, f.hh[m[0] as usize]);
            let who = who.strip_prefix("The ").map_or(who.clone(), |w| format!("the {w}"));
            format!("{who}{} {what}", if who.ends_with('s') { "'" } else { "'s" })
        }
        _ => name,
    }
}

/// 3,011.
pub(super) fn number(n: usize) -> String {
    if n < 1000 {
        return n.to_string();
    }
    format!("{},{:03}", number(n / 1000), n % 1000)
}

/// "4 living, 2 undead inside, doors broken".
fn in_words(k: &Kept, t: &There) -> String {
    let inside = if matches!(k, Kept::Building(_)) { " inside" } else { " there" };
    let mut s = match (t.living, t.undead) {
        (0, 0) => format!("Nobody{inside}"),
        (n, 0) => format!("{} living{inside}", number(n)),
        (0, z) => format!("Nobody living, {} undead{inside}", number(z)),
        (n, z) => format!("{} living, {} undead{inside}", number(n), number(z)),
    };
    if t.broken {
        s.push_str(", doors broken");
    }
    if t.dark {
        s.push_str(", no power");
    }
    s
}

/// Something that befell somebody: to whom first, what, all it befell, what to know it by when it is asked for again.
type Befell = (i64, Beat, Vec<i64>, String);

/// What has befallen each of these from tick `from` on, each thing once and by name.
pub(super) fn befallen(v: View, who: &[i64], from: i64, dev: bool) -> Result<Vec<Befell>> {
    let mut told: Vec<Befell> = vec![];
    for &q in who {
        // (most ticks bring most people nothing, and their whole past need not be read for that)
        let was = v.then(from).standing(q)?;
        let same =
            was.zip(v.standing(q)?).is_some_and(|(a, b)| (a.place, a.alive, a.gone) == (b.place, b.alive, b.gone));
        // (what they became may have gone about for long, and be no more only now)
        let up = match v.undead_of(q)? {
            Some(u) => u.1 >= from || v.undead_end(u.0)?.is_some_and(|t| t >= from),
            None => false,
        };
        let heard = v.news_heard(q, from)?;
        // (nor of those close to them: a death they have not heard of is in their story all the same)
        let mut lost = false;
        for (k, _) in v.facts().close_to(q) {
            lost |= v.then(from).standing(k)?.is_some_and(|s| s.alive) && v.standing(k)?.is_some_and(|s| !s.alive);
        }
        if same && !heard && !up && !lost && v.about(What::Person, q, from)?.is_empty() {
            continue;
        }
        let mine = Teller { named: true, live: true, ..whole(v, q, dev)? };
        let mut beats = mine.beats()?;
        beats.retain(|b| b.t >= from && b.kind != "before");
        // (a scratch and a bite by the same one in one tick are one wound, and the bite says it)
        let events = v.about(What::Person, q, from)?;
        let wound = |b: &Beat| events.iter().find(|e| b.kind == "bitten" && b.rests.contains(&Rest::Line(e.n)));
        let bites: Vec<_> = beats.iter().filter_map(wound).filter(|e| e.kind == "bitten").collect();
        let as_bite = |s: &Event| bites.iter().any(|e| (e.t, deed(e, "z")) == (s.t, deed(s, "z")));
        let scratches: Vec<bool> =
            beats.iter().map(|b| wound(b).is_some_and(|e| e.kind == "scratched" && as_bite(e))).collect();
        for (b, _) in beats.into_iter().zip(scratches).filter(|x| !x.1) {
            // ("her sister": of whom, where nobody has been named)
            let own = format!(", {} ", mine.hers(q));
            let b = match b.kind {
                "loss" => Beat { head: b.head.replacen(&own, &format!(", {}'s ", mine.name(q)), 1), ..b },
                _ => b,
            };
            // (the same thing is asked for more than once, and is to be known again: also a death that is
            // told by one of the family later than by another)
            // (of one death each hears in a way of their own)
            let kind = |b: &Beat| match b.kind {
                "loss" => "death".to_string(),
                "news" => format!("news to {q}"),
                k => k.to_string(),
            };
            // (a meeting rests on the line in which one of them set out for it: one search can find several)
            let met = matches!(b.kind, "met" | "reunited");
            let line =
                b.rests.iter().find_map(|r| if let Rest::Line(n) = r { Some(*n) } else { None }).filter(|_| !met);
            // (some went, some ran, some were left by them: one departure, whoever tells of it and whatever it turns
            // out to have been)
            let went = matches!(b.kind, "run" | "move" | "evacuate" | "go" | "leave" | "supplies" | "parted");
            let of = |r: &Rest| if let Rest::Move(m, t) = r { (went && *t == b.t).then_some(*m) } else { None };
            let came = b.rests.iter().filter_map(|r| if let Rest::Move(m, _) = r { Some(*m) } else { None }).min();
            let key = match (b.rests.iter().filter_map(of).min(), line) {
                _ if b.kind == "reach" => format!("{} came {}", b.t, came.unwrap_or(q)),
                (Some(m), _) => format!("{} went {m}", b.t),
                (_, Some(n)) => format!("{} of {n}", kind(&b)),
                _ => format!("{} {} {q}", b.t, b.kind),
            };
            let said = plain(&b.head);
            // (that he is with her again, where it says that she is with him again)
            let other = named(&b.head);
            let again = |a: i64, o: &Beat| {
                o.kind == "reunited"
                    && b.kind == "reunited"
                    && o.t == b.t
                    && other.contains(&a)
                    && named(&o.head).contains(&q)
            };
            let twin =
                told.iter_mut().find(|(a, o, _, k)| *k == key || o.t == b.t && plain(&o.head) == said || again(*a, o));
            match twin {
                // (whoever died, before those who lost them)
                Some(o) if o.1.kind == "loss" && b.kind == "death" => {
                    o.2.insert(0, q);
                    (o.0, o.1) = (q, b);
                }
                // (that they ran, or were parted, before that they left)
                Some(o) if went && matches!(b.kind, "run" | "parted") && !matches!(o.1.kind, "run" | "parted") => {
                    o.2.push(q);
                    (o.0, o.1) = (q, b);
                }
                // (that somebody went on without a child is seen where the child is)
                Some(o)
                    if events
                        .iter()
                        .any(|e| Some(e.n) == line && e.kind == "kin_went_on" && deed(e, "b") == Some(q)) =>
                {
                    o.2.push(q);
                    o.0 = q;
                }
                Some(o) => o.2.push(q),
                None => told.push((q, b, vec![q], key)),
            }
        }
    }
    // (what one of them did to another as one of the undead the other's own line says)
    told.retain(|(q, b, ..)| b.kind != "undead" || !named(&b.head).iter().any(|m| m != q && who.contains(m)));
    told.sort_by_key(|x| x.0);
    in_order(&mut told, |(_, b, ..)| (b.t, b.kind, noted(&b.rests)));
    Ok(told)
}

pub(super) fn as_json(f: &Facts, told: &[Befell]) -> Vec<Value> {
    let one = |(q, b, all, key): &Befell| {
        let mut x = b.to_json(f);
        x["key"] = json!(key);
        x["who"] = json!(q);
        x["all"] = json!(all);
        x
    };
    told.iter().map(one).collect()
}

/// The answer to `{"do":"since"}`: how the kept people and places are, what happened to them from tick
/// `from` on, and, with `county`, what became of the county meanwhile: how many live, are dead and are up,
/// then and now, and its news.
pub fn since(v: View, kept: &[Kept], from: i64, county: bool, dev: bool) -> Result<Value> {
    let f = v.facts();
    let from = from.clamp(0, v.tick());
    let mut people = vec![];
    let mut who = vec![];
    for q in kept.iter().filter_map(|k| if let Kept::Person(q) = k { Some(*q) } else { None }) {
        let t = whole(v, q, dev)?;
        let Some(s) = v.standing(q)? else { continue };
        let (how, _) = fares(&t, q, &s, s.knows_bitten)?;
        let up = risen(&v, q)?;
        // (that they got up may come long after their death, and is no beat of its own; put down as it rose, it is
        // told with the death)
        let rose = v.undead_of(q)?;
        let rose = match rose {
            Some((z, t)) if v.undead_end(z)?.is_none_or(|e| e > t) => Some(t),
            _ => None,
        };
        who.push(q);
        people.push(json!({"id": q, "name": f.person(q), "age": f.age[q as usize], "looks": looks(f, q),
                           "how": if up.is_some() { "turned" } else { how }, "variant": up.as_ref().and_then(|r| r.variant),
                           "up": rose, "rose": rose.map(|t| clock(f, t)), "state": plain(&state(&t)?)}));
    }
    let befell = befallen(v, &who, from, dev)?;
    let mut out = json!({"kind": "since", "tick": v.tick(), "from": from, "clock": clock(f, from), "people": people,
                         "beats": as_json(f, &befell), "places": [], "lasted": lasting(f, v.tick() - from)});
    let some = kept.iter().any(|k| !matches!(k, Kept::Person(_)));
    if !some && !county {
        return Ok(out);
    }
    let (Some(now), Some(was)) = (v.frame()?, v.then(from).frame()?) else { return Ok(out) };
    let mut places = vec![];
    for k in kept {
        let (kind, id, events) = match k {
            Kept::Person(_) => continue,
            Kept::Building(b) => (3, *b, v.about(What::Building, *b, from)?),
            Kept::Town(n, a) => (4, *n as i64, {
                let mut all = v.happened_in(*a, from)?;
                all.retain(|e| weight(&e.kind) == Weight::County);
                all
            }),
        };
        let mut said: Vec<Value> = vec![];
        for e in events.iter().filter(|e| e.t >= from && weight(&e.kind) >= Weight::Life) {
            // (nor is a bite told of here before the bitten know)
            let a = e.says["a"].as_i64().filter(|_| !dev && e.kind == "bitten");
            if a.map_or(Ok(false), |a| noticed(v, a, e).map(|n| !n))? {
                continue;
            }
            let Some(text) = sentence_of(v, e, dev) else { continue };
            if said.iter().rev().take(3).any(|l| l["text"] == text.as_str()) {
                continue;
            }
            said.push(json!({"tick": e.t, "kind": e.kind, "text": text, "key": format!("{} of {}", e.kind, e.n),
                             "day": format!("Day {}", e.t.div_euclid(f.per_day)), "hour": hour(f, e.t, e.t),
                             "who": e.says["a"].as_i64()}));
        }
        let more = said.len().saturating_sub(OF_A_PLACE);
        let (a, b) = (there(f, &was, k), there(f, &now, k));
        places.push(json!({
            "kind": kind, "id": id, "name": if kind == 3 { upper(called(f, id)) } else { String::new() },
            "state": in_words(k, &b), "was": in_words(k, &a), "living": [a.living, b.living], "undead": [a.undead, b.undead],
            "broken": [a.broken, b.broken], "events": said.split_off(more), "more": more,
        }));
    }
    out["places"] = json!(places);
    if county {
        let of = |fr: &Frame| {
            let dead = fr.people.iter().filter(|r| r.s & state::DEAD != 0).count();
            // (who got out and turned out there is one of the dead)
            let gone = fr.people.iter().filter(|r| r.s & (state::DEAD | state::GONE) == state::GONE).count();
            let up = fr.undead.iter().filter(|r| r.s & (state::DEAD | state::GONE) == 0).count();
            json!({"living": fr.people.len() - fr.people.iter().filter(|r| r.s & (state::DEAD | state::GONE) != 0).count(),
                   "undead": up, "dead": dead, "gone": gone})
        };
        let mut news: Vec<Value> = vec![];
        for e in v.since(from, |k| weight(k) == Weight::County)? {
            let Some(text) = sentence_of(v, &e, dev) else { continue };
            if e.t < from || news.iter().rev().take(4).any(|l| l["text"] == text.as_str()) {
                continue;
            }
            let of = |k: &str| e.says[k].as_f64();
            let house = e.says["bld"].as_u64().map(|b| (f64::from(f.b_x[b as usize]), f64::from(f.b_y[b as usize])));
            let at = of("x").zip(of("y")).or(house);
            news.push(json!({"tick": e.t, "day": format!("Day {}", e.t.div_euclid(f.per_day)), "hour": hour(f, e.t, e.t),
                             "text": text, "who": e.says["a"].as_i64(), "at": at.map(|(x, y)| json!({"x": x, "y": y}))}));
        }
        let more = news.len().saturating_sub(NEWS);
        out["county"] = json!({"was": of(&was), "is": of(&now), "news": news.split_off(more), "more": more});
    }
    Ok(out)
}
