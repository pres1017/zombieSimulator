//! What the fields of the log's lines stand for: who and what a line is about, who of them knows
//! it, and what in it nobody could know yet.
//!
//! The log is written for whoever knows the engine: `"to":21927` is a building in one line and a
//! person in another. This is the one place that says which.

/// What a number in a line is the number of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum What {
    Person,
    Building,
    Group,
    /// One of the undead, by its own number (who it was: [`super::View::undead_of`]).
    Undead,
    /// A square kilometer, for what happened outdoors.
    Square,
}

pub const WHATS: [What; 5] = [What::Person, What::Building, What::Group, What::Undead, What::Square];

impl What {
    pub(super) fn column(self) -> &'static str {
        match self {
            What::Person => "of.people",
            What::Building => "of.buildings",
            What::Group => "of.groups",
            What::Undead => "of.undead",
            What::Square => "of.squares",
        }
    }
}

/// What `key` holds in a line of this kind: the number (or list of numbers) of something, or None
/// for a plain value. No answer at all for a key this table has never heard of.
pub fn role(kind: &str, key: &str) -> Option<Option<What>> {
    use What::*;
    // the same key, meaning something else in some kinds
    match (kind, key) {
        ("special_down" | "brute_breach" | "breach" | "raid", "bitten") => return Some(None),
        ("day" | "refuge_toll", "dead") | ("broadcast", "heard" | "told") | ("day", "aware") => return Some(None),
        ("special" | "special_down" | "howl" | "brute_breach", "was") => return Some(Some(Person)),
        ("vote" | "route_incident" | "enclave" | "rule", "was") => return Some(None),
        ("drive" | "errand" | "errand_end" | "boat" | "breakdown" | "escort" | "word_of", "to") => {
            return Some(Some(Building))
        }
        ("routine_cannot_travel" | "routine_no_ride" | "routine_unreachable", "to" | "from") => {
            return Some(Some(Building))
        }
        ("vote", "to") => return Some(None), // a person, a building or a group, by what is voted on
        ("boat", "frm") => return Some(Some(Building)),
        ("child_waiting", "for") => return Some(Some(Building)),
        ("took_in" | "fight", "child") => return Some(None),
        ("fight", "dead") => return Some(Some(Person)),
        _ => {}
    }
    Some(Some(match key {
        "a" | "b" | "from" | "by" | "child" | "carer" | "with" | "stays_for" | "heard" | "thief" | "old" | "leader"
        | "acting" | "put_down_by" | "zp" | "victim" | "patient" | "sent_by" | "about" | "word_from" => Person,
        "people" | "members" | "party" | "told" | "also" | "occupants" | "lost" | "defenders" | "deputies"
        | "objectors" | "bitten" | "scratched" | "broke" | "killed" | "got_out" | "afraid" => Person,
        "bld" | "tgt" | "back_to" => Building,
        "g" | "g2" => Group,
        "z" => Undead,
        "t" | "k" | "x" | "y" | "n" | "v" | "id" | "d" | "h" | "m" | "to" | "out" | "frm" | "why" | "what" | "how"
        | "text" | "note" | "name" | "kind" | "place" | "room" | "outcome" | "exit" | "cause" | "part" | "gun"
        | "style" | "news" | "via" | "said" | "mode" | "shot" | "clock" | "arms" | "drawn" | "values" | "posts"
        | "opts" | "cut" | "need" | "w" | "p" | "ph" | "specials" | "z_n" => return Some(None),
        "acts" | "again" | "against" | "alive" | "at_x" | "at_y" | "aware" | "backed" | "bitten_at" | "bought"
        | "breaches" | "came" | "car" | "cast_out" | "chasers" | "contained" | "crawling" | "danger" | "day"
        | "days" | "days_left" | "dead" | "down" | "eats_last" | "empty" | "enclaves" | "errand" | "escaped"
        | "escaped_healthy" | "escaped_infected" | "family" | "fear" | "feeder" | "fl" | "food" | "food_days"
        | "fought" | "found" | "free" | "froze" | "fuel" | "gate" | "got" | "group" | "groups" | "hens" | "home"
        | "home_gone" | "hours" | "houses" | "infected" | "inside" | "into" | "kills" | "knew" | "late" | "left"
        | "level" | "liters" | "living" | "mean_cond" | "meds" | "ammo" | "water" | "source" | "chronic"
        | "n_inside" | "n_out" | "ne" | "night" | "no" | "no_engines" | "odd" | "offer" | "ok" | "origin"
        | "outside_incidents" | "partner" | "passed" | "peak" | "pick" | "power" | "presence" | "pressing"
        | "pressure" | "quiet" | "restocked" | "returned" | "right" | "road" | "scout" | "scratch" | "screening"
        | "seen" | "share" | "shots" | "size" | "skill" | "slow" | "spare" | "strength" | "streets" | "stress"
        | "support" | "tick" | "timer_min" | "to_x" | "to_y" | "travelling" | "trust" | "turned_outside" | "tx"
        | "ty" | "until" | "virulence" | "wise" | "witnesses" | "phone" | "post" | "yes" | "young" | "zombies"
        | "zombies_near" | "held_hours" | "minutes" | "km" | "rival" | "volunteers" | "phase" | "sellers"
        | "stocked" | "unheard" | "word" | "word_days" => return Some(None),
        _ => return None,
    }))
}

/// Is a line about this place? What people learn of one, or think of doing about it, is no part of
/// what happened there.
pub(super) fn happened_there(kind: &str, key: &str) -> bool {
    key == "bld" && kind != "learn"
}

/// How far what a line tells of reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weight {
    /// One step of a day: a drive, a decision, a blow in a fight.
    Detail,
    /// A turn in someone's life.
    Life,
    /// News to the whole county.
    County,
}

impl Weight {
    pub fn named(name: &str) -> Option<Weight> {
        Some(match name {
            "detail" => Weight::Detail,
            "life" => Weight::Life,
            "county" => Weight::County,
            _ => return None,
        })
    }
}

const COUNTY: [&str; 46] = [
    "alert",
    "all_clear",
    "blackouts",
    "bunker",
    "cordon",
    "cordon_lifted",
    "day",
    "enclave",
    "fuel_delivery",
    "guard_in",
    "guard_out",
    "harvest_start",
    "horde_siege",
    "outbreak",
    "outcome",
    "outside",
    "outside_staff",
    "place_opens",
    "place_resumes",
    "place_set_back",
    "plant_off",
    "plant_on",
    "power_out",
    "quit_post",
    "radio_station_silent",
    "raid",
    "raid_end",
    "raid_repelled",
    "refuge_closed",
    "refuge_fell",
    "refuge_named",
    "refuge_toll",
    "reports",
    "returned",
    "roadblock_overrun",
    "roadblocks",
    "route_incident",
    "start",
    "storm",
    "strain",
    "sweep",
    "town_retaken",
    "turned_outside",
    "walked_in",
    "water_back",
    "water_out",
];

const LIFE: [&str; 95] = [
    "amputation",
    "back_to_school",
    "back_to_work",
    "bitten",
    "bitten_outside",
    "bond",
    "bond_broken",
    "brawl",
    "breach",
    "breakdown",
    "breakup",
    "broke_away",
    "cast_out",
    "challenge",
    "comes_along",
    "conceal",
    "confess",
    "courting",
    "crash",
    "death",
    "decoy",
    "discharged",
    "drowned",
    "escaped",
    "exiled",
    "fetch_child",
    "fever",
    "for_good",
    "found_child",
    "grief",
    "group_end",
    "group_formed",
    "group_join",
    "group_leave",
    "guilt",
    "held_off",
    "help",
    "home_again",
    "isolate",
    "kin_stayed",
    "kin_went_on",
    "led_out",
    "left_behind",
    "locked_away",
    "mistaken",
    "new_leader",
    "no_sign",
    "no_way",
    "offroad",
    "out_of_fuel",
    "parted",
    "pulled_off",
    "put_down_turning",
    "radio_help",
    "raid_planned",
    "raid_turn_back",
    "rations",
    "reached_refuge",
    "realises_bite",
    "recognised_bite",
    "restore_failed",
    "restored",
    "rose",
    "rule",
    "rules",
    "school_reopens",
    "scratched",
    "set_back",
    "shelves_empty",
    "shot_stranger",
    "sniped",
    "special_down",
    "split",
    "stays_waiting",
    "stole_food",
    "stranded",
    "succession",
    "supply",
    "talked_down",
    "together",
    "took_in",
    "turned",
    "turned_back",
    "turned_back_cordon",
    "turned_from_door",
    "understands",
    "vote",
    "waited_for",
    "walk_out",
    "walked_out",
    "warned_off",
    "went_down",
    "went_to_turned",
    "with_partner",
    "word_of",
];

/// How far a kind of line reaches: what to show of a county, of a life, and only on asking.
pub fn weight(kind: &str) -> Weight {
    match () {
        _ if COUNTY.binary_search(&kind).is_ok() => Weight::County,
        _ if LIFE.binary_search(&kind).is_ok() => Weight::Life,
        _ => Weight::Detail,
    }
}

/// What a line gives away of the future or of what nobody saw: never shown in any view.
pub fn secret(kind: &str, key: &str) -> bool {
    matches!((kind, key), ("bitten", "timer_min"))
}

/// Which of the people a line names know of what it says. The others are in it without knowing
/// (who the dead man at the door used to be; who took the food).
pub fn knows(kind: &str, key: &str) -> bool {
    match kind {
        // one person's own thoughts and secrets
        "decide" | "trust" | "guilt" | "conceal" | "shrugs_off" | "realises_bite" | "understands" | "near_miss"
        | "bond" | "learn" | "owe" | "word_of" | "no_sign" => key == "a",
        "grief" | "aware" | "learn_rule" => key != "b" || kind == "learn_rule",
        "stole_food" => key == "a",
        "mistaken" | "shot_stranger" | "sniped" => matches!(key, "a" | "b"),
        "special" | "special_down" | "howl" | "brute_breach" => matches!(key, "a" | "people"),
        "death" | "turned" | "rose" => key == "put_down_by",
        // the errand is about someone who is not there
        "errand" | "errand_end" => !matches!(key, "about" | "patient"),
        "raid_end" | "raid_turn_back" | "refuge_toll" => key != "lost",
        "cast_out" | "exiled" => true,
        _ => !matches!(key, "zp" | "thief" | "about" | "was" | "lost" | "occupants"),
    }
}

/// What the people in a line would call what it tells of: that a bite carries nothing shows only
/// hours later, and until then it is a bite.
pub(super) fn as_told(kind: &str) -> &str {
    match kind {
        "bite_clean" => "bitten",
        _ => kind,
    }
}

/// What a line says that the people in it could not have told you.
pub(super) fn unknown_to_them(kind: &str, key: &str) -> bool {
    secret(kind, key) || matches!(key, "zp" | "was" | "thief" | "right") || (key == "bitten_at" && kind == "turned")
}

/// The top-level fields of a line, each with its value as written.
pub fn fields(line: &str) -> impl Iterator<Item = (&str, &str)> {
    let b = line.as_bytes();
    let mut at = 1; // past the brace
    std::iter::from_fn(move || {
        if at >= b.len() || b[at] != b'"' {
            return None;
        }
        let k0 = at + 1;
        let k1 = k0 + b[k0..].iter().position(|&c| c == b'"')?;
        let v0 = k1 + 2; // the quote and the colon
        let (mut i, mut depth, mut quoted) = (v0, 0usize, false);
        while i < b.len() {
            match b[i] {
                b'\\' if quoted => i += 1,
                b'"' => quoted = !quoted,
                _ if quoted => {}
                b'[' | b'{' => depth += 1,
                b']' | b'}' if depth > 0 => depth -= 1,
                b',' | b'}' if depth == 0 => break,
                _ => {}
            }
            i += 1;
        }
        at = i + 1;
        Some((line.get(k0..k1)?, line.get(v0..i)?))
    })
}

/// The whole numbers in a value: one, or a list of them; of a list of lists, the first in each.
pub fn numbers(v: &str) -> impl Iterator<Item = i64> + '_ {
    let list = v.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(v);
    let nested = list.starts_with('[');
    let parts = list.split(if nested { "],[" } else { "," });
    parts.filter_map(move |x| {
        let x = if nested { x.trim_start_matches('[').split(',').next()? } else { x };
        x.trim().parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every field the engine writes in a line, in any run, is one [`role`] knows: read off the
    /// engine's own source, for the many lines no short run has.
    #[test]
    fn every_field_written_is_known() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tick");
        let mut n = 0;
        for f in std::fs::read_dir(dir).unwrap() {
            let Ok(src) = std::fs::read_to_string(f.unwrap().path()) else { continue }; // (a folder)
            for ev in src.split("Ev::new(\"").skip(1) {
                let (kind, ev) = ev.split_once('"').unwrap();
                for call in [".i(", ".f(", ".s(", ".raw("] {
                    for rest in ev.split(call).skip(1) {
                        let Some(rest) = rest.trim_start().strip_prefix('"') else { continue };
                        let Some((key, after)) = rest.split_once('"') else { continue };
                        if after.trim_start().starts_with(',') {
                            assert!(role(kind, key).is_some(), "nobody has said what {key:?} is in {kind:?}");
                            n += 1;
                        }
                    }
                }
            }
        }
        assert!(n > 500, "{n}");
    }

    /// Every kind given a weight is one the engine writes, and is found.
    #[test]
    fn weights_are_of_kinds_there_are() {
        let src = |d: &str| {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(d);
            let files = std::fs::read_dir(dir).unwrap().filter_map(|f| std::fs::read_to_string(f.unwrap().path()).ok());
            files.collect::<String>()
        };
        let all = src("src/tick") + &src("src/start");
        for (kinds, w) in [(&COUNTY[..], Weight::County), (&LIFE[..], Weight::Life)] {
            for k in kinds {
                assert!(all.contains(&format!("\"{k}\"")), "no line is a {k:?}");
                assert_eq!(weight(k), w, "{k}");
            }
        }
        assert_eq!(weight("decide"), Weight::Detail);
    }

    #[test]
    fn a_line_comes_apart() {
        let l = r#"{"t":5,"k":"fight","people":[1, 22,3],"why":"a \"b\", {c}","specials":{"x":[1]},"n":-4}"#;
        let f: Vec<_> = fields(l).collect();
        assert_eq!(f[2], ("people", "[1, 22,3]"));
        assert_eq!(f[3], ("why", r#""a \"b\", {c}""#));
        assert_eq!((f[4], f[5], f.len()), (("specials", r#"{"x":[1]}"#), ("n", "-4"), 6));
        assert_eq!(numbers(f[2].1).collect::<Vec<_>>(), [1, 22, 3]);
        assert_eq!(numbers("-4").collect::<Vec<_>>(), [-4]);
        assert_eq!(numbers(r#""road""#).count(), 0);
        assert_eq!(numbers("[[7,null,2],[8,1,null]]").collect::<Vec<_>>(), [7, 8]);
    }
}
