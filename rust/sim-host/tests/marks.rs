//! What the outbreak leaves behind (`marks`): the same whether one watched or not, whether a run was
//! played through or opened again, there to stay, and never there for no reason.

use std::sync::Arc;

use sim_core::history::record::state;
use sim_core::observe::Event;
use sim_host::marks::{read, tally, Mark, Marks, What};
use sim_host::proto::gait::dist;
use sim_host::proto::land::Land;
use sim_host::proto::live::Live;
use sim_host::proto::scars::{pic, thing, BESIEGED, BURNT, GIVEN_UP, MOST_DECALS, MOST_THINGS};
use sim_host::proto::staged::Play;
use sim_host::proto::street::{self, STREETS};
use sim_host::{Host, Phase, Setup, Snap};

mod common;
use common::{begin, begin_with, digest, eye, wait, Dir, TICKS};

fn at(h: &mut Host, t: i64) -> Arc<Snap> {
    h.until(t);
    let mut out = None;
    wait(h, |h| h.status().tick >= t && h.status().phase == Phase::Paused);
    for _ in 0..500 {
        out = h.snap().or(out);
        if out.as_ref().is_some_and(|s| s.tick == t) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    out.unwrap()
}

#[test]
fn marks_are_the_same_after_opening_the_run_again_and_none_goes() {
    let d = Dir::new("marks");
    // (one in which much happens on the first night)
    let lively = |name: &str| begin_with(&d, name, "configs/small.yaml", &["run.seed=6"]);
    let mut h = lively("through");
    let half = at(&mut h, TICKS / 2).marks.since(0);
    let whole = at(&mut h, TICKS);
    let all = whole.marks.since(0);
    let how = tally(&whole.marks);
    assert!(how[&What::Bitten] > 3 && how[&What::Turned] + how[&What::Died] > 0, "{how:?}");
    // (fights put some of the undead down, and what of it is indoors has its floor)
    assert!(
        how[&What::Fought] > 0 && all.iter().any(|m| m.what == What::Fought && m.b >= 0 && m.floor >= 0),
        "{how:?}"
    );
    // what was there is there still, in its place
    assert!(half.len() < all.len() && all[..half.len()] == half);
    assert!(all.iter().is_sorted_by_key(|m| m.t) && all.iter().all(|m| i64::from(m.t) <= whole.tick));
    let end = digest(&mut h);
    drop(h);

    // put away half way and taken up again
    let dir = d.0.join("parts");
    let mut h = lively("parts");
    at(&mut h, TICKS / 2);
    drop(h);
    let mut h = Host::start(Setup::Open { dir, save: None });
    wait(&h, |h| h.status().phase != Phase::Starting);
    let again = at(&mut h, TICKS);
    assert_eq!(again.marks.since(0), all);
    assert_eq!(digest(&mut h), end);
    // (and those who were put down before it was opened lie where they did)
    let lie = |s: &Snap| {
        let u = &s.undead;
        (0..u.s.len()).map(|k| (u.s[k] & 1, u.at[k], u.x[k].to_bits(), u.y[k].to_bits())).collect::<Vec<_>>()
    };
    assert_eq!(lie(&again), lie(&whole));
    // since when they do is known again as well: by that it is told who has been taken away
    assert!(whole.fell.iter().any(|t| *t > 0));
    assert_eq!(again.fell, whole.fell);
}

/// Where the pictures on the ground, the weeds and the things lie that are drawn about a place.
fn drawn(live: &mut Live, p: (f32, f32), ppm: f32) -> [Vec<(f32, f32)>; 3] {
    // (a view that is new takes a few frames)
    (0..40).for_each(|_| live.frame(eye(p.0, p.1, ppm, 1.0)));
    let d = &live.scars().drawn;
    let at = |v: &Vec<f32>| v.as_chunks::<20>().0.iter().map(|c| (c[3], -c[11])).collect::<Vec<_>>();
    // (bins and bicycles stand there in the best of times; they are for the test below)
    let always = [thing::CHIMNEY, thing::BIN, thing::BIKE];
    let things = d.things.iter().enumerate().filter(|t| !always.contains(&t.0)).flat_map(|t| at(t.1));
    [at(&d.decals), at(&d.weeds), things.collect()]
}

fn made(real: &Snap, days: i64, marks: &[Mark]) -> Arc<Snap> {
    let mut s = real.clone();
    s.tick += days * 288;
    s.marks = Marks::default();
    s.marks.add(marks);
    Arc::new(s)
}

#[test]
fn a_place_shows_what_happened_there_and_time_alone_does_nothing() {
    let d = Dir::new("scars");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let real = (*at(&mut h, 3)).clone();
    let new = || Live::new(map.clone(), land.clone());
    let mut live = new();

    // a hundred days on and nothing happened: nothing to see, all over the county
    live.take(made(&real, 100, &[]));
    for v in map.houses.iter().step_by(40) {
        let all = drawn(&mut live, (v.x, v.y), 4.0);
        assert!(all.iter().all(Vec::is_empty), "{all:?}");
    }
    let worn = |live: &Live| live.states().chunks(4).filter(|s| s[0] & (BESIEGED | GIVEN_UP | BURNT) != 0).count();
    assert_eq!(worn(&live), 0);

    // people died in a street, and the undead who did it are long gone
    let t = &map.towns[0];
    let (p, now) = ((t.x + 9.0, t.y - 4.0), real.tick as i32);
    let mark = |what, x: f32, days: i32| Mark {
        t: now + days * 288,
        what,
        x,
        y: p.1,
        b: -1,
        room: 0,
        who: -1,
        n: 3,
        floor: -1,
    };
    let mut row: Vec<Mark> = (0..6).map(|k| mark(What::Died, p.0 + 2.0 * k as f32, 0)).collect();
    let mut live = new();
    live.take(made(&real, 60, &row));
    let here = drawn(&mut live, p, 12.0);
    assert!(here[0].len() >= 6 && here[0].iter().all(|a| dist(*a, p) < 25.0), "{here:?}");
    assert!(drawn(&mut live, (p.0 + 200.0, p.1), 12.0)[0].is_empty());
    // rain and people who came back take some of it away, but not all
    row.extend([mark(What::Storm, 0.0, 5), mark(What::CameBack, p.0, 9)]);
    row.sort_by_key(|m| m.t);
    let mut live = new();
    live.take(made(&real, 60, &row));
    let after = drawn(&mut live, p, 12.0);
    assert!(!after[0].is_empty() && after[0].len() <= here[0].len(), "{here:?} {after:?}");
}

#[test]
fn a_yard_goes_wild_only_when_the_last_of_the_house_is_gone() {
    let d = Dir::new("yard");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let mut real = (*at(&mut h, 3)).clone();
    let of = |b: i32| (0..map.homes.len()).filter(|&k| map.homes[k] == b).map(|k| k as i32).collect::<Vec<_>>();
    let b = (0..map.houses.len() as i32).find(|&b| of(b).len() == 2).unwrap();
    real.houses[b as usize * 4 + 1] = 0;
    let v = &map.houses[b as usize];
    let mark = |what, who: i32| Mark { t: real.tick as i32, what, x: v.x, y: v.y, b, room: 0, who, n: 1, floor: -1 };
    let wild = |row: &[Mark]| {
        let mut live = Live::new(map.clone(), land.clone());
        live.take(made(&real, 30, row));
        live.states()[b as usize * 4] & GIVEN_UP != 0
    };
    // (the log tells twice of who dies of a bite)
    let one = [mark(What::Perished, of(b)[0]), mark(What::Turned, of(b)[0])];
    assert!(!wild(&one));
    // (the other one dies of thirst, or gets out of the county)
    for last in [What::Perished, What::Left] {
        assert!(wild(&[one[0], one[1], mark(last, of(b)[1])]));
    }
    // (or they left in a hurry: until somebody comes back)
    let fled = mark(What::Fled, of(b)[0]);
    assert!(wild(&[fled]));
    assert!(!wild(&[fled, mark(What::CameBack, of(b)[0])]));
}

#[test]
fn everybody_who_died_somewhere_is_counted_there_once_whatever_they_died_of() {
    let d = Dir::new("counted");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let real = (*at(&mut h, 3)).clone();
    let b = (0..map.houses.len()).find(|&b| map.houses[b].kind == 0).unwrap();
    let v = &map.houses[b];
    let mark =
        |what, who: i32| Mark { t: real.tick as i32, what, x: v.x, y: v.y, b: b as i32, room: 0, who, n: 1, floor: -1 };
    // how many died there by the list and by the dots, and how many pictures lie on its floors
    let told = |row: &[Mark]| {
        let mut live = Live::new(map.clone(), land.clone());
        live.take(made(&real, 1, row));
        live.inside.open(&map, &land, Some((b as u32, 0)));
        let floor = drawn(&mut live, (v.x, v.y), 14.0)[0].len();
        let s = live.scars();
        let dots: Vec<_> = s.losses(row.len()).collect();
        assert!(dots.iter().all(|p| *p == (v.x, v.y)));
        (s.worst(6).iter().map(|w| w.1).collect::<Vec<_>>(), dots.len(), floor)
    };
    use What::{Died, Left, Perished, Turned};
    assert_eq!(told(&[]), (vec![], 0, 0));
    // of thirst alone: counted, and no blood
    assert_eq!(told(&[mark(Perished, 1)]), (vec![1], 1, 0));
    // getting away is not dying
    assert_eq!(told(&[mark(Left, 1)]), (vec![], 0, 0));
    // one killed there, one dead of thirst and one who got away
    let mixed = told(&[mark(Died, 1), mark(Perished, 2), mark(Left, 3)]);
    assert_eq!((&mixed.0[..], mixed.1), (&[2][..], 2));
    assert_eq!(mixed.2, told(&[mark(Died, 1)]).2);
    // a bite: the log tells of it twice
    let bite = told(&[mark(Perished, 1), mark(Turned, 1)]);
    assert_eq!((&bite.0[..], bite.1), (&[1][..], 1));
    assert!(bite.2 > 0);
}

#[test]
fn as_many_are_counted_as_died_in_a_run_and_the_same_once_it_is_opened_again() {
    let d = Dir::new("thirst");
    // (who misses one meal dies of thirst: so many do within a day)
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["humans.thirst_death_days=0.3"]);
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let count = |s: &Arc<Snap>| {
        let mut live = Live::new(map.clone(), land.clone());
        live.take(s.clone());
        let mut dots: Vec<_> = live.scars().losses(s.marks.len()).map(|p| (p.0.to_bits(), p.1.to_bits())).collect();
        dots.sort_unstable();
        (dots, live.scars().worst(6))
    };
    at(&mut h, TICKS / 2);
    let whole = at(&mut h, TICKS);
    let how = tally(&whole.marks);
    let dead = whole.people.s.iter().filter(|s| *s & state::DEAD != 0).count();
    let mut row = whole.marks.since(0);
    row.retain(|m| {
        m.what == What::Perished && !whole.marks.since(0).iter().any(|o| o.what == What::Turned && o.who == m.who)
    });
    println!("{dead} dead, {} of them of no bite and in no fight; {how:?}", row.len());
    assert!(!row.is_empty() && row.len() < dead);
    let told = count(&whole);
    assert_eq!(told.0.len(), dead);
    drop(h);
    let mut h = Host::start(Setup::Open { dir: d.0.join("run"), save: None });
    wait(&h, |h| h.status().phase != Phase::Starting);
    let again = at(&mut h, TICKS);
    assert_eq!(count(&again), told);
}

#[test]
fn all_that_is_drawn_comes_from_something_that_happened_near() {
    let d = Dir::new("causes");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let mut live = Live::new(map.clone(), Arc::new(Land::new(&map)));
    let now = at(&mut h, TICKS);
    live.take(now.clone());
    let row = now.marks.since(0);
    assert!(!tally(&now.marks).contains_key(&What::Burnt), "the engine knows no fire");
    // (what of it is about a building may lie all around that; a car left on the road is drawn where it is not in
    // anybody's way)
    let near = |p: (f32, f32)| {
        row.iter().any(|m| {
            let about = usize::try_from(m.b).ok().map(|b| &map.houses[b]);
            let car = matches!(m.what, What::LeftCar | What::Crashed);
            let r = about.map_or(if car { 36.0 } else { 24.0 }, |v| 24.0 + v.w.max(v.d));
            dist((m.x, m.y), p) < r || about.is_some_and(|v| dist((v.x, v.y), p) < r)
        })
    };
    let cars: Vec<_> = (0..now.cars.x.len()).map(|k| (now.cars.x[k], now.cars.y[k])).collect();
    let by_car = |p: (f32, f32)| cars.iter().any(|c| dist(*c, p) < 36.0);
    let gone = |k: usize| now.people.s[k] & (state::DEAD | state::GONE) != 0;
    let (mut all, mut wild) = (0, 0);
    for (b, v) in map.houses.iter().enumerate() {
        let [marks, weeds, things] = drawn(&mut live, (v.x, v.y), 14.0);
        all += marks.len();
        assert!(marks.len() <= 2600 + weeds.len() && weeds.len() <= 1500);
        for p in things {
            assert!(near(p) || by_car(p), "a thing at {p:?}");
        }
        if weeds.is_empty() {
            assert!(marks.iter().all(|p| near(*p) || by_car(*p)), "about building {b}");
        }
        // a yard goes wild only if nobody of those who lived there is left or they fled, and nobody else is in it
        if live.states()[b * 4] & GIVEN_UP != 0 {
            wild += 1;
            let lived: Vec<_> = (0..map.homes.len()).filter(|&k| map.homes[k] == b as i32).collect();
            let fled = row.iter().any(|m| m.what == What::Fled && m.b == b as i32);
            let left = lived.iter().all(|&k| gone(k)) || fled;
            assert!(!lived.is_empty() && left && now.houses[b * 4 + 1] == 0, "{b}");
        }
    }
    assert!(all > 20, "{all}");
    println!("{all} marks, {wild} yards gone wild, {} events", row.len());
}

#[test]
fn the_staged_street_changes_by_what_is_told_and_gives_the_run_back() {
    let d = Dir::new("street-scene");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let real = at(&mut h, 40);
    let mut live = Live::new(map.clone(), land.clone());
    live.take(real.clone());
    let was = live.states();
    let mut ends = vec![];
    for which in 0..STREETS.len() {
        let s = street::scene(&map, &land, &real, which).expect("a street in every county");
        let from = s.steps[0].at;
        assert!(s.steps.len() >= 5 && s.steps.iter().all(|s| s.at == from), "seen from one place");
        assert!(s.steps.windows(2).all(|w| w[1].snap.tick >= w[0].snap.tick));
        let mut play = Play::begin(s, &mut live);
        let mut n = 0.0;
        while play.next(&mut live) {
            n += 60.0;
            live.frame(eye(from.0, from.1, 8.0, 1000.0 * which as f32 + n));
        }
        live.frame(eye(from.0, from.1, 8.0, 1000.0 * which as f32 + n + 60.0));
        let [marks, weeds, _] = drawn(&mut live, from, 8.0);
        let bits = |b: u8| live.states().chunks(4).filter(|s| s[0] & b != 0).count();
        ends.push((marks.len(), weeds.len(), bits(BURNT)));
        play.end(&mut live, Some(real.clone()));
        assert_eq!(live.states(), was);
    }
    let (lost, held) = (ends[0], ends[1]);
    assert!(lost.0 > held.0 && lost.1 > 50 && held.1 == 0 && lost.2 == 1 && held.2 == 0 && held.0 > 0, "{ends:?}");
}

/// Everybody away but those named: people who lie dead, by number, building (or -1) and place.
fn dead(
    real: &Snap,
    days: i64,
    who: &[(usize, i32, (f32, f32))],
    undead: &[(i32, (f32, f32))],
    row: &[Mark],
) -> Arc<Snap> {
    let mut s = (*made(real, days, row)).clone();
    s.people.s.fill(state::GONE);
    s.undead = s.people.clone();
    s.undead.s.fill(state::DEAD);
    (s.undead.x, s.undead.y) = (vec![0.0; s.undead.s.len()], vec![0.0; s.undead.s.len()]);
    s.undead.at.fill(-1);
    s.was = vec![-1; s.undead.s.len()];
    s.fell = vec![i32::MIN; s.undead.s.len()];
    for &(k, b, at) in who {
        (s.people.s[k], s.people.at[k], s.people.x[k], s.people.y[k]) = (state::DEAD, b, at.0, at.1);
        s.people.floor[k] = 0;
    }
    for (z, &(fell, at)) in undead.iter().enumerate() {
        (s.fell[z], s.undead.x[z], s.undead.y[z]) = (fell, at.0, at.1);
    }
    Arc::new(s)
}

#[test]
fn blood_and_casings_are_only_where_somebody_was_hurt_or_shot() {
    let d = Dir::new("evidence");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let real = (*at(&mut h, 3)).clone();
    let street = land.road(&map, map.towns[0].x, map.towns[0].y, 200.0).unwrap().1;
    let house = map.houses.iter().position(|v| v.kind == 0).unwrap();
    let door = (map.houses[house].x, map.houses[house].y);
    // how much blood, of the living and the undead, how many heaps of casings, and what else
    let seen = |row: &[Mark], p: (f32, f32)| {
        let mut live = Live::new(map.clone(), land.clone());
        live.take(made(&real, 1, row));
        (0..40).for_each(|_| live.frame(eye(p.0, p.1, 9.0, 1.0)));
        let pics: Vec<u8> = live.scars().drawn.decals.as_chunks::<20>().0.iter().map(|c| c[16] as u8).collect();
        let count = |of: &dyn Fn(u8) -> bool| pics.iter().filter(|p| of(**p)).count();
        (count(&|p| p <= pic::FEET), count(&|p| p == pic::CASES), count(&|p| p > pic::FEET && p != pic::CASES))
    };
    for (what, b, p) in [
        (What::Overrun, -1, street),
        (What::Roadblock, -1, street),
        (What::Besieged, house as i32, door),
        (What::Breached, house as i32, door),
        (What::ShelterFell, house as i32, door),
        (What::Shelter, house as i32, door),
        (What::Emptied, house as i32, door),
    ] {
        // (many of each: what one of them draws is a throw of the dice)
        let of =
            |what, b, n| (0..12).map(move |k| Mark { t: k, what, x: p.0, y: p.1, b, room: 0, who: -1, n, floor: -1 });
        let alone: Vec<Mark> = of(what, b, 60).collect();
        let (blood, shots, rest) = seen(&alone, p);
        assert_eq!((blood, shots), (0, 0), "{what:?} alone");
        assert!(rest > 0 || matches!(what, What::Roadblock | What::Shelter), "{what:?} leaves something");
        // what the run tells of besides is there on its own account, whatever else happened
        for (with, wanted) in
            [(What::Shots, (0, 1)), (What::Bitten, (1, 0)), (What::Died, (1, 0)), (What::Fought, (1, 0))]
        {
            let mut row = alone.clone();
            row.extend(of(with, -1, 12));
            let (blood, shots, more) = seen(&row, p);
            assert_eq!((blood.min(1), shots.min(1)), wanted, "{what:?} with {with:?}");
            assert_eq!(more, rest, "{what:?} with {with:?}");
            let only = seen(&of(with, -1, 12).collect::<Vec<_>>(), p);
            assert_eq!((only.0, only.1), (blood, shots), "{with:?} with {what:?} and without");
        }
    }
}

#[test]
fn whoever_is_shot_from_a_window_leaves_nothing_in_the_house() {
    let d = Dir::new("window");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let real = (*at(&mut h, 3)).clone();
    let b = map.houses.iter().zip(&map.floors).position(|v| *v.1 > 1).unwrap();
    let v = &map.houses[b];
    // how much blood lies on a floor of it with the roof off, after what the log tells
    let on = |floor: i8, lines: &[String]| {
        let mut row = vec![];
        for l in lines {
            read(&Event::read(0, l).unwrap(), &|b| Some((map.houses[b].x, map.houses[b].y)), &mut row);
        }
        let mut live = Live::new(map.clone(), land.clone());
        live.take(made(&real, 1, &row));
        live.inside.open(&map, &land, Some((b as u32, floor)));
        (0..40).for_each(|_| live.frame(eye(v.x, v.y, 14.0, 1.0)));
        live.scars().drawn.decals.as_chunks::<20>().0.iter().filter(|c| c[16] as u8 <= pic::FEET).count()
    };
    // from the window: who shot, how many, and the house they stood in
    let window = format!("{{\"t\":3,\"k\":\"kill\",\"a\":1,\"n\":4,\"bld\":{b}}}");
    // hand to hand on a floor of it, with the line that credits the one who did it
    let inside = |fl: usize| {
        format!(
            "{{\"t\":3,\"k\":\"combat\",\"ph\":\"close\",\"people\":[1],\"p\":[[1,\"axe\",null,2,1,null,null]],\
             \"z\":[[0,null,\"down\",[1],null,null]],\"bld\":{b},\"fl\":{fl},\"x\":{},\"y\":{}}}",
            v.x.round(),
            v.y.round()
        )
    };
    assert_eq!((on(0, std::slice::from_ref(&window)), on(1, std::slice::from_ref(&window))), (0, 0));
    assert_eq!((on(0, &[inside(0)]), on(1, &[inside(0)])), (1, 0));
    assert_eq!((on(0, &[inside(1)]), on(1, &[inside(1)])), (0, 1));
    assert_eq!(on(0, &[inside(0), window]), 1);
}

#[test]
fn whoever_was_taken_away_stays_away_whatever_happens_there_afterwards() {
    let d = Dir::new("taken");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let real = (*at(&mut h, 3)).clone();
    let now = real.tick as i32;
    let t = &map.towns[0];
    let street = land.road(&map, t.x, t.y, 200.0).unwrap().1;
    let home = (0..map.houses.len()).find(|&b| map.houses[b].kind == 0).unwrap();
    let house = (map.houses[home].x, map.houses[home].y);
    for (b, p) in [(-1, street), (home as i32, house)] {
        let mark = |what, day: i32, who: i32| Mark {
            t: now + day * 288,
            what,
            x: p.0,
            y: p.1,
            b,
            room: 0,
            who,
            n: 1,
            floor: -1,
        };
        let near = (p.0 + 3.0, p.1 + 2.0);
        let who = [(1, b, p), (2, b, near)];
        // the undead: one put down before it was tidied, one after
        let fallen = [(now + 288, (p.0 - 3.0, p.1)), (now + 9 * 288, (p.0 - 4.0, p.1 + 2.0))];
        let undead: &[_] = if b < 0 { &fallen } else { &[] };
        let row =
            [mark(What::Died, 1, 1), mark(What::CameBack, 5, -1), mark(What::Bitten, 8, 2), mark(What::Died, 9, 2)];
        let bodies = |days: i64, who: &[_], row: &[Mark]| {
            let mut live = Live::new(map.clone(), land.clone());
            live.take(dead(&real, days, who, undead, row));
            let open = (b >= 0).then_some((b as u32, 0));
            live.inside.open(&map, &land, open);
            for k in 0..8 {
                live.frame(eye(p.0, p.1, 14.0, 1.0 + k as f32 * 0.03));
            }
            let mut ids: Vec<u32> = live.seen().filter(|s| s.0 == sim_host::Kind::Person).map(|s| s.1).collect();
            ids.sort_unstable();
            (live.shown.bodies, ids)
        };
        // (those out of doors are not touched, so only their number is known)
        let both = usize::from(b < 0) * 2;
        assert_eq!(bodies(2, &who[..1], &row[..1]).0, 1 + both, "one lies there");
        assert_eq!(bodies(7, &who[..1], &row[..2]).0, both / 2, "taken away");
        let last = bodies(10, &who, &row);
        assert_eq!(last.0, 1 + both / 2, "a bite and another death there bring nobody back");
        if b >= 0 {
            assert_eq!(last.1, [2]);
        }
    }
}

#[test]
fn a_dense_place_is_made_ready_bit_by_bit_and_within_its_limits() {
    let d = Dir::new("dense");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let mut live = Live::new(map.clone(), Arc::new(Land::new(&map)));
    let real = (*at(&mut h, 3)).clone();
    let (t, now) = (&map.towns[0], real.tick as i32);
    // six thousand deaths, overrun posts and emptied shops in one square: far more than one run has
    let what = [What::Died, What::Overrun, What::Emptied, What::Roadblock];
    let row: Vec<Mark> = (0..6000)
        .map(|k| {
            let b = if k % 4 == 2 { 0 } else { -1 };
            let (x, y) = (t.x + (k % 40) as f32 * 0.5, t.y + (k / 40 % 40) as f32 * 0.5);
            Mark { t: now, what: what[k % 4], x, y, b, room: 0, who: -1, n: 1, floor: -1 }
        })
        .collect();
    live.take(made(&real, 1, &row));
    // the clock stands still and so does the view
    let (mut frames, mut before) = (0, usize::MAX);
    loop {
        live.frame(eye(t.x, t.y, 4.0, 1.0));
        frames += 1;
        let d = &live.scars().drawn;
        assert!(d.decals.len() <= MOST_DECALS * 20 && d.things.iter().all(|t| t.len() <= MOST_THINGS * 20));
        assert!(d.waiting < before && before.min(6000) - d.waiting <= 250, "{} of {before}", d.waiting);
        before = d.waiting;
        if before == 0 {
            break;
        }
    }
    assert!((18..=24).contains(&frames), "{frames}");
}

/// Homes that were left in a hurry show it: a mark at a home, for somebody who lives there, and no more light than
/// the grid can feed.
#[test]
fn a_home_left_in_a_hurry_is_told_of_once_somebody_who_lives_there_has_gone() {
    let d = Dir::new("fled");
    let h = begin(&d, "run");
    let map = h.map().unwrap();
    h.until(TICKS);
    wait(&h, |h| h.snap().is_some_and(|s| s.tick == TICKS));
    let s = loop {
        h.until(TICKS + 1);
        if let Some(s) = h.snap().filter(|s| s.tick == TICKS + 1) {
            break s;
        }
    };
    let fled: Vec<_> = s.marks.since(0).into_iter().filter(|m| m.what == What::Fled).collect();
    assert!(fled.len() > 20, "{} homes were left", fled.len());
    for m in fled {
        assert_eq!(map.homes[m.who as usize], m.b, "{m:?}");
        assert!(m.n >= 1);
    }
}

/// A street tells whether anybody keeps it: the bins stand or lie, the light follows (`life`), a town that was taken
/// back carries the marks of those who searched it. And nobody's front is against a neighbor's wall.
#[test]
fn a_street_shows_whether_its_homes_are_kept() {
    let d = Dir::new("kept");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::of(&map, true));
    let shut = (0..map.houses.len() as u32).filter(|&k| map.houses[k as usize].kind < 22 && land.shut(k)).count();
    assert!(shut <= 3, "{shut} buildings face a wall");

    let mut real = (*at(&mut h, 3)).clone();
    let t = &map.towns[0];
    let homes: Vec<i32> = (0..map.houses.len() as i32)
        .filter(|&b| map.homes.contains(&b))
        .filter(|&b| dist((map.houses[b as usize].x, map.houses[b as usize].y), (t.x, t.y)) < 500.0)
        .collect();
    let mut look = |empty: bool, row: &[Mark]| {
        homes.iter().for_each(|&b| real.houses[b as usize * 4 + 1] = u8::from(!empty));
        let mut live = Live::new(map.clone(), land.clone());
        live.take(made(&real, 8, row));
        (0..40).for_each(|_| live.frame(eye(t.x, t.y, 4.0, 1.0)));
        // (what stands has its up axis upright, what lies has not)
        let things = &live.scars().drawn.things;
        let bins = things[thing::BIN].as_chunks::<20>().0;
        let down = bins.iter().filter(|b| b[5] < 0.5).count();
        (live.life((t.x, t.y)).unwrap(), bins.len(), down, things[thing::SEARCHED].len() / 20)
    };
    let now = 3;
    let mark = |what, b: i32, x: f32, y: f32| Mark { t: now, what, x, y, b, room: 0, who: -1, n: 1, floor: -1 };
    let (life, bins, down, searched) = look(false, &[]);
    assert!(life == 1.0 && bins > 0 && down == 0 && searched == 0, "{life} {bins} {down} {searched}");
    let house = |b: i32| (map.houses[b as usize].x, map.houses[b as usize].y);
    let mut row: Vec<Mark> = homes.iter().map(|&b| mark(What::Fled, b, house(b).0, house(b).1)).collect();
    let (life, _, down, searched) = look(true, &row);
    assert!(life == 0.0 && down > bins / 2 && searched == 0, "{life} {down} of {bins} {searched}");
    row.push(mark(What::Cleared, -1, t.x, t.y));
    row.extend(homes.iter().map(|&b| mark(What::CameBack, b, house(b).0, house(b).1)));
    let (life, _, down, searched) = look(false, &row);
    assert!((0.5..0.9).contains(&life) && down == 0 && searched > 0, "{life} {down} {searched}");
}
