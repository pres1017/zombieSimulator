//! Who came where, and when: people moved by hand, tick by tick, and what the stories and the pages of several say of it.
//! Whatever the engine does with its seeds, these are the parties that were told wrong once.

mod common;

use std::path::Path;

use common::Dir;
use serde_json::Value;
use sim_core::history::{History, View};
use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::save::Store;
use sim_core::start;
use sim_core::state::generated::Sim;
use sim_core::tick::Run;
use sim_host::story::{self, Of};

const WALK: i8 = 1;
const INSIDE: i8 = 0;
const SEEK_SAFE: i8 = 11;
const FOLLOW: i8 = 23;
const STAY: i8 = 1;

struct Scene {
    _dir: Dir,
    store: Store,
    run: Run,
}

impl Scene {
    fn new(name: &str) -> Scene {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let st = stage::run(&root, Some(Path::new("configs/small.yaml")), &["run.outbreak=false".into()]).unwrap();
        let cfg = &st.config_after;
        let n = stage::int_of(cfg.path("county.population"), "county.population").unwrap();
        let profile = Profile::from_config(cfg).unwrap();
        let pop = pop::generate(&st.world, &profile, &NameTables::bundled().unwrap(), st.seed, n).unwrap();
        let sp = SchedProfile::from_config(cfg).unwrap();
        let mut sc = sched::generate(&st.world, &pop, &sp, st.seed).unwrap();
        let ordinary = sc.clone();
        let (cp, scen) = (CastProfile::from_config(cfg).unwrap(), Scenario::from_config(cfg).unwrap());
        let c = cast::generate(&st.world, &pop, &mut sc, &sp, &cp, &scen, st.seed).unwrap();
        let s = start::build(&st, &pop, &ordinary, &sc, c.clone()).unwrap();
        let tz = s.snapshot.encode("test").unwrap();
        let native = start::file::encode(&pop, &sc, &c, &s.native, &sim_core::sha256::hex(&tz));
        let dir = Dir::new(name);
        let (store, run) = Store::create(&dir.0.join("run"), s.snapshot, native).unwrap();
        Scene { _dir: dir, store, run }
    }

    /// Until tick `t` nothing happens to anybody.
    fn until(&mut self, t: i64) {
        while self.run.sim().tick < t {
            self.run.tick_by_hand(|_| (), &[]);
        }
    }

    fn at(&mut self, t: i64, act: impl FnOnce(&mut Sim), says: &[String]) {
        self.until(t);
        self.run.tick_by_hand(act, says);
    }

    fn past(&self) -> History {
        self.store.history_of(&self.run).unwrap()
    }
}

/// `who` are in building `b`, and know of it all.
fn inside(s: &mut Sim, who: &[usize], b: i32) {
    for &p in who {
        let (x, y) = (s.world.b.x.data[b as usize], s.world.b.y.data[b as usize]);
        let h = &mut s.H;
        (h.b.data[p], h.x.data[p], h.y.data[p]) = (b, x, y);
        (h.mode.data[p], h.moving.data[p], h.action.data[p], h.aware.data[p]) = (INSIDE, false, STAY, true);
    }
}

/// `who` are in the street, the first of them leading.
fn outside(s: &mut Sim, who: &[usize]) {
    for (k, &p) in who.iter().enumerate() {
        let h = &mut s.H;
        h.b.data[p] = -1;
        (h.mode.data[p], h.moving.data[p]) = (WALK, true);
        h.action.data[p] = if k == 0 { SEEK_SAFE } else { FOLLOW };
    }
}

/// Three grown-ups of one family, and three houses that are nobody's home among them.
fn people(s: &Sim) -> (Vec<usize>, Vec<i32>) {
    let h = &s.H;
    let of = h.hh_members.iter().find(|m| m.iter().filter(|&&p| h.age.data[p as usize] >= 18).count() >= 3).unwrap();
    let who: Vec<usize> = of.iter().map(|&p| p as usize).filter(|&p| h.age.data[p] >= 18).take(3).collect();
    let mut homes: Vec<i32> = h.home.data.iter().copied().filter(|&b| b != h.home.data[who[0]]).collect();
    homes.sort_unstable();
    homes.dedup();
    (who, homes.into_iter().step_by(40).take(3).collect())
}

/// Everything that is told of them: the rows of the pages of several, and each one's own story.
/// (tick, kind, whom it names or is about, its words with their links)
fn told(v: View, who: &[usize]) -> Vec<(i64, String, Vec<i64>, String)> {
    let all: Vec<i64> = who.iter().map(|&p| p as i64).collect();
    let mut out = vec![];
    for of in [Of::These(all.clone()), Of::Family(all[0]), Of::Company(all[1])] {
        let page = story::lines(v, &of, false).unwrap();
        let (_, wrong) = story::arrivals_checked(&v, page["rows"].as_array().unwrap()).unwrap();
        assert!(wrong.is_empty(), "{wrong:#?}");
        for r in page["rows"].as_array().unwrap() {
            let text = |k: &str| r[k].as_str().unwrap_or_default();
            let named = story::named(text("head"));
            let of = if named.is_empty() {
                r["who"].as_array().unwrap().iter().filter_map(Value::as_i64).collect()
            } else {
                named
            };
            out.push((
                r["tick"].as_i64().unwrap(),
                text("kind").into(),
                of,
                format!("{}. {}", text("head"), text("note")),
            ));
        }
    }
    for &p in &all {
        for b in story::beats(v, p, false).unwrap() {
            let mut of = story::named(&b.head);
            of.push(p);
            out.push((b.t, b.kind.into(), of, format!("{}. {}", b.head, b.why.join(". "))));
        }
    }
    out
}

/// When these pages have `p` come to `b`: the ticks of the rows that say so as a thing of their own.
fn arrivals(rows: &[(i64, String, Vec<i64>, String)], p: usize) -> Vec<i64> {
    let mut at: Vec<i64> = rows.iter().filter(|r| r.1 == "reach" && r.2.contains(&(p as i64))).map(|r| r.0).collect();
    at.sort_unstable();
    at.dedup();
    at
}

/// East Navarro, severe, seed 19, as engine 15 played it: Alfonso (`a`) leads Brian and his small daughter Christy out
/// at 12:25; within minutes she cannot keep up and her father stays with her. Alfonso is let in elsewhere at tick 200.
/// The two come back to the house they had left at tick 225.
#[test]
fn one_goes_on_and_two_turn_back() {
    let mut s = Scene::new("brian");
    let (who, houses) = people(s.run.sim());
    let [a, b, c] = who[..] else { unreachable!() };
    let (left, other, church) = (houses[0], houses[1], houses[2]);
    s.at(150, |x| inside(x, &[a, b, c], left), &[]);
    let decides = format!("\"k\":\"decide\",\"a\":{a},\"pick\":\"seek_safe\",\"tgt\":{church},\"danger\":1.6");
    s.at(197, |x| outside(x, &[a, b, c]), &[decides]);
    let slow = format!("\"k\":\"left_behind\",\"a\":{a},\"b\":{c},\"slow\":0.6");
    let stays = format!("\"k\":\"kin_stayed\",\"a\":{b},\"also\":[],\"b\":{c},\"leader\":{a},\"people\":[]");
    s.at(198, |_| (), &[slow, stays]);
    s.at(200, |x| inside(x, &[a], other), &[]);
    s.at(225, |x| inside(x, &[b, c], left), &[]);
    s.until(240);
    let h = s.past();
    let rows = told(h.now(), &who);
    println!("{rows:#?}");
    assert_eq!(arrivals(&rows, a), [200]);
    assert_eq!(arrivals(&rows, b), [225]);
    assert_eq!(arrivals(&rows, c), [225]);
    // and where: the one to the house that let them in, the two back to the one they had left
    for (t, _, _, says) in rows.iter().filter(|r| r.1 == "reach") {
        let to = if *t == 200 { other } else { left };
        assert!(says.contains(&format!("<b{to}|")), "{t}: {says}");
    }
}

/// Three set out for one house. The first is there at tick 60, the second a quarter of an hour later, and in between the
/// first is scratched there. Nobody came before that who came after it.
#[test]
fn a_quarter_of_an_hour_is_not_nothing() {
    for between in [true, false] {
        let mut s = Scene::new(if between { "between" } else { "quiet" });
        let (who, houses) = people(s.run.sim());
        let [a, b, c] = who[..] else { unreachable!() };
        s.at(20, |x| inside(x, &[a, b, c], houses[0]), &[]);
        let decides = format!("\"k\":\"decide\",\"a\":{a},\"pick\":\"seek_safe\",\"tgt\":{},\"danger\":1.6", houses[2]);
        s.at(50, |x| outside(x, &[a, b, c]), &[decides]);
        s.at(60, |x| inside(x, &[a], houses[1]), &[]);
        let hurt = format!("\"k\":\"scratched\",\"a\":{a},\"bld\":{},\"part\":\"left arm\",\"z\":3", houses[1]);
        s.at(61, |_| (), if between { std::slice::from_ref(&hurt) } else { &[] });
        s.at(63, |x| inside(x, &[b, c], houses[1]), &[]);
        s.until(80);
        let h = s.past();
        let rows = told(h.now(), &who);
        println!("{rows:#?}");
        let came = |p: usize| arrivals(&rows, p);
        if between {
            assert_eq!((came(a), came(b), came(c)), (vec![60], vec![63], vec![63]), "{rows:#?}");
        }
        for (t, kind, of, says) in &rows {
            if kind == "reach" {
                assert!(!(of.contains(&(a as i64)) && of.contains(&(b as i64))), "as one: {t} {says}");
            }
            // (told with the setting out, it is of all of them, and no more has happened on the way)
            assert!(kind == "reach" || !between || !says.contains("instead"), "before its time: {t} {says}");
        }
    }
}

/// Of whoever is out because something runs out at home it is said what: food, water, or medicine and for whom. Who is out
/// to look around or to barter is on no such run, however little there is at home. Only those wait of whom the record has
/// that it is for them, and only as long as they are where it began.
#[test]
fn an_errand_is_for_what_it_is_for() {
    let mut s = Scene::new("errands");
    let (who, houses) = people(s.run.sim());
    let [a, b, c] = who[..] else { unreachable!() };
    s.at(20, |x| inside(x, &[a, b, c], houses[0]), &[]);
    let mut seen = vec![];
    for (k, what) in ["food", "water", "meds", "scout", "trade"].into_iter().enumerate() {
        let t = 30 + 20 * k as i64;
        let patient = if what == "meds" { format!(",\"patient\":{c}") } else { String::new() };
        let line = format!(
            "\"k\":\"errand\",\"a\":{a},\"id\":{k},\"what\":\"{what}\",\"bld\":{},\"to\":{},\"n\":1,\"people\":[{b}],\"days_left\":1.2{patient}",
            houses[0], houses[1]
        );
        s.at(t, |x| outside(x, &[a]), &[line]);
        s.until(t + 3);
        // (those it was for have gone to another house since)
        s.at(t + 4, |x| inside(x, &[b, c], houses[1]), &[]);
        s.until(t + 5);
        let h = s.past();
        let f = h.now().facts();
        let first = |p: usize| f.person(p as i64).split(' ').next().unwrap().to_string();
        let all = story::unfolding(h.at(t + 2)).unwrap()["all"].clone();
        let of: Vec<&Value> =
            all.as_array().unwrap().iter().filter(|x| x["kind"] == "supplies" || x["kind"] == "food").collect();
        let moved = || {
            let mut v = story::unfolding(h.at(t + 5)).unwrap()["all"].as_array().unwrap().clone();
            v.retain(|x| x["kind"] == "supplies" || x["kind"] == "food");
            (v.len(), v[0]["with"].clone(), v[0]["more"].clone())
        };
        match what {
            "food" | "water" => {
                // (C lives with them and is there, but the record does not have it that it is for C)
                let waits = format!("{} waits for ", first(b));
                assert!(of[0]["more"].as_str().unwrap().starts_with(&waits), "{of:?}");
                assert_eq!(of[0]["with"], serde_json::json!([b]));
                assert_eq!(moved(), (1, serde_json::json!([]), serde_json::json!("")), "nobody is there any more");
                let says = format!("{} is out for {what}: there is hardly any left", first(a));
                assert_eq!((of.len(), of[0]["text"].as_str().unwrap()), (1, says.as_str()), "{of:?}");
            }
            "meds" => {
                let says = of[0]["text"].as_str().unwrap();
                let to = format!("{} is out for medicine for {}, ", first(a), first(c));
                assert!(says.starts_with(&to) && says.ends_with("has hardly any left"), "{says}");
                assert_eq!(of[0]["with"], serde_json::json!([c]));
                assert_eq!(moved().1, serde_json::json!([]), "{c} is somewhere else");
            }
            _ => assert!(of.is_empty(), "{what}: {of:?}"),
        }
        assert!(!all.to_string().contains("food") || what == "food", "{what}: {all}");
        seen.push(what);
        let ends = format!("\"k\":\"errand_end\",\"a\":{a},\"id\":{k},\"what\":\"{what}\",\"end\":\"back\"");
        s.at(t + 8, |x| inside(x, &[a, b, c], houses[0]), &[ends]);
    }
    assert_eq!(seen.len(), 5);
}

/// A scratch that took is no bite. Once they know what it means the list, the caption, the story's head and the lines
/// about it all call it a scratch; before that nothing says that they carry anything.
#[test]
fn a_scratch_is_called_a_scratch() {
    for bite in [false, true] {
        let mut s = Scene::new(if bite { "bite" } else { "scratch" });
        let (who, houses) = people(s.run.sim());
        let [a, b, c] = who[..] else { unreachable!() };
        s.at(20, |x| inside(x, &[a, b, c], houses[0]), &[]);
        let kind = if bite { "bitten" } else { "scratched" };
        // (somebody was scratched before, and it came to nothing)
        let before = format!("\"k\":\"scratched\",\"a\":{a},\"bld\":{},\"part\":\"left leg\",\"z\":3", houses[0]);
        s.at(25, |_| (), &[before]);
        let wound = format!("\"k\":\"{kind}\",\"a\":{a},\"bld\":{},\"part\":\"left arm\",\"z\":4", houses[0]);
        s.at(30, |x| x.H.infected.data[a] = true, &[wound]);
        s.until(40);
        let words = |s: &Scene| {
            let h = s.past();
            let v = h.now();
            let ill: Vec<Value> = story::unfolding(v).unwrap()["all"].as_array().unwrap().clone();
            let ill: Vec<String> =
                ill.iter().filter(|x| x["kind"] == "ill").map(|x| x["text"].as_str().unwrap().into()).collect();
            let seen = story::watch(v, a as i64, 35, None, false).unwrap();
            let me = seen["people"].as_array().unwrap().iter().find(|x| x["id"] == a).unwrap().clone();
            let state = story::story(v, a as i64, false).unwrap()["state"].as_str().unwrap().to_string();
            let lines: Vec<String> = story::beats(v, a as i64, false)
                .unwrap()
                .iter()
                .filter(|b| b.t >= 35)
                .map(|b| format!("{}. {}", b.head, b.why.join(". ")))
                .collect();
            (ill, me, state, lines)
        };
        let (ill, me, state, _) = words(&s);
        assert!(ill.is_empty() && me["ill"].is_null() && me["how"] == "well", "nobody knows: {ill:?} {me}");
        assert!(!state.contains("cratched") && !state.contains("itten"), "nobody knows: {state}");
        let knows = format!("\"k\":\"recognised_bite\",\"a\":{b},\"b\":{a},\"bld\":{}", houses[0]);
        let tells = format!("\"k\":\"confess\",\"a\":{a},\"b\":{c},\"bld\":{}", houses[0]);
        s.at(42, |x| x.H.knows_bitten.data[a] = true, &[knows, tells]);
        s.until(54);
        let (ill, me, state, lines) = words(&s);
        println!("{ill:?} {} {state} {lines:?}", me["ill"]["text"]);
        let (is, not) = if bite { ("bitten", "scratch") } else { ("scratched", "bit") };
        assert!(ill.len() == 1 && ill[0].contains(&format!("was {is} two hours ago, and knows")), "{ill:?}");
        assert_eq!(me["ill"]["since"], 30);
        assert_eq!(me["note"], is);
        for text in ill.iter().chain([&state, &me["ill"]["text"].as_str().unwrap().to_string()]).chain(&lines) {
            let (is, text) = (&is[..3], text.to_lowercase());
            assert!(text.contains(is) && !text.contains(not), "{text}");
        }
        assert!(!lines.is_empty());
    }
}
