//! What a player sets for a new run: a named outbreak (`severity`) to begin with, and then by hand
//! how often a bite and a scratch infect, how much it takes to put an undead down, and which special
//! undead rise. Besides, and whatever the name: how it begins, and whether an ordinary day comes first.
//!
//! What was left as the name has it still varies with the strain, near the name. What was changed is
//! played as it was set: no strain moves it (`strain.keep`). The rules end up in the run's own
//! configuration, which its saves carry, so a run keeps them whatever the names mean later.

use serde_json::{json, Map, Value};

use super::severity::{self, Severity};
use super::strain;
use crate::tick::origin::{ORIGINS, SURPRISE};

/// The special undead: the configuration's name, what a player reads, and what it is.
pub const KINDS: [(&str, &str, &str); 4] = [
    ("runner", "Runners", "Fast, until their legs give out"),
    ("lurker", "Lurkers", "Silent: the first lunge comes before anyone sees it"),
    ("howler", "Howlers", "Their scream draws the undead from a kilometer around"),
    ("brute", "Brutes", "They break doors, and it takes guns to put one down"),
];
/// Of all who rise, as the configuration has it, before the strain.
const SHARES: [f64; 4] = [0.0053, 0.005, 0.003, 0.0001];
/// How it can begin (`tick::origin`): the configuration's name, what a player reads, and what it is.
pub const BEGINNINGS: [(&str, &str, &str); 6] = [
    (ORIGINS[0], "Emergency room", "An ambulance brings in a man with a bite. Others went home with theirs."),
    (ORIGINS[1], "Behind closed doors", "People all over the county sit at home with a bite they think nothing of."),
    (ORIGINS[2], "One work shift", "People who work side by side, and then go home to their families."),
    (ORIGINS[3], "Over the county line", "It has already happened next door. They come on foot, group after group."),
    (ORIGINS[4], "Patient Zero", "One person living an ordinary life, until it shows. It may even end there."),
    (SURPRISE, "Surprise me", "One of these. Find out which by watching. The closing report tells."),
];
/// The ordinary day before it: from six in the morning to eight in the evening.
const MORNING: [&str; 2] = ["run.start_hour=6", "run.outbreak_after_min=840"];

const BITE: f64 = 1.0;
const SCRATCH: f64 = 0.25;

const TOUGH: &str = "encounter.zombie_toughness";
/// How durable the undead can be made: 1 is what the ordinary strain has.
pub const DURABILITY: (f64, f64) = (0.25, 8.0);

/// How a new run is to be played.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub severity: String,
    /// The chance that a bite, or a scratch, infects: 0 to 1.
    pub bite: f64,
    pub scratch: f64,
    pub durability: f64,
    /// Whether any special undead rise at all.
    pub specials: bool,
    /// Of all who rise, in the order of [`KINDS`]; the rest are ordinary.
    pub shares: [f64; 4],
    /// One of [`BEGINNINGS`].
    pub origin: String,
    /// An ordinary day first.
    pub morning: bool,
}

/// To the thousandth, as the screen shows it: what reads the same is the same.
fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// The same of a share, a few of which are of one in ten thousand.
fn finer(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn named(key: &str) -> Result<&'static Severity, String> {
    severity::of(key).ok_or_else(|| {
        let all: Vec<_> = severity::SEVERITIES.iter().map(|s| s.key).collect();
        format!("no outbreak is called {key:?} (there are: {})", all.join(", "))
    })
}

impl Rules {
    /// A named outbreak as it comes, in a county (the name of its configuration).
    pub fn of(key: &str, county: &str) -> Result<Rules, String> {
        let v = named(key)?.virulence_in(county);
        let share = |k: usize| finer(SHARES[k] * strain::usual(&format!("specials.{}", KINDS[k].0), v));
        Ok(Rules {
            severity: key.into(),
            bite: BITE,
            scratch: SCRATCH,
            durability: round(strain::usual(TOUGH, v)),
            specials: true,
            shares: [0, 1, 2, 3].map(share),
            origin: ORIGINS[0].into(),
            morning: false,
        })
    }

    /// From what a screen or a file says: `{"severity": ..., "bite": ..., "shares": {"runner": ...}}`.
    /// What it leaves out is as the named outbreak has it.
    pub fn read(v: &Value, county: &str) -> Result<Rules, String> {
        let o = v.as_object().ok_or("the rules of a run are a table")?;
        let key = o.get("severity").and_then(Value::as_str).ok_or("the rules name no outbreak")?;
        let mut r = Rules::of(key, county)?;
        let num = |v: &Value, what: &str| v.as_f64().ok_or_else(|| format!("{what} is a number, not {v}"));
        for (k, v) in o {
            match k.as_str() {
                "severity" => {}
                "bite" => r.bite = num(v, k)?,
                "scratch" => r.scratch = num(v, k)?,
                "durability" => r.durability = num(v, k)?,
                "specials" => r.specials = v.as_bool().ok_or("specials is on or off")?,
                "origin" => r.origin = v.as_str().ok_or("origin is a name")?.into(),
                "morning" => r.morning = v.as_bool().ok_or("morning is on or off")?,
                "shares" => {
                    for (kind, x) in v.as_object().ok_or("shares is a table")? {
                        let i = KINDS.iter().position(|n| n.0 == kind);
                        r.shares[i.ok_or_else(|| format!("no special undead is called {kind:?}"))?] = num(x, kind)?;
                    }
                }
                _ => return Err(format!("a run has no rule called {k:?}")),
            }
        }
        r.check()?;
        Ok(r)
    }

    /// What is wrong with them, for the player to read.
    pub fn check(&self) -> Result<(), String> {
        for (what, x) in [("bite", self.bite), ("scratch", self.scratch)] {
            if !(0.0..=1.0).contains(&x) {
                return Err(format!("The chance that a {what} infects goes from 0% to 100%."));
            }
        }
        if !(DURABILITY.0..=DURABILITY.1).contains(&self.durability) {
            return Err(format!("Durability goes from {:.0}% to {:.0}%.", DURABILITY.0 * 100.0, DURABILITY.1 * 100.0));
        }
        // (`contains` is false for what is no number too)
        if let Some(k) = (0..4).find(|&k| !(0.0..=1.0).contains(&self.shares[k])) {
            return Err(format!("The share of {} goes from 0% to 100%.", KINDS[k].1.to_lowercase()));
        }
        if !BEGINNINGS.iter().any(|b| b.0 == self.origin) {
            return Err(format!("no outbreak begins {:?}", self.origin));
        }
        let all = self.shares.iter().sum::<f64>();
        if self.specials && all > 1.0 + 1e-9 {
            return Err(format!(
                "The special undead come to {:.1}% of all, which is more than there are.",
                all * 100.0
            ));
        }
        Ok(())
    }

    /// Of all who rise, those who are nothing special.
    pub fn standard(&self) -> f64 {
        if self.specials {
            (1.0 - self.shares.iter().sum::<f64>()).max(0.0)
        } else {
            1.0
        }
    }

    /// Which of them are not as the named outbreak has them.
    pub fn changed(&self, county: &str) -> Result<Vec<&'static str>, String> {
        let p = Rules::of(&self.severity, county)?;
        let far = |a: f64, b: f64| round(a) != round(b);
        let shares = self.specials && (0..4).any(|k| finer(self.shares[k]) != finer(p.shares[k]));
        Ok([
            ("bite", far(self.bite, p.bite)),
            ("scratch", far(self.scratch, p.scratch)),
            ("durability", far(self.durability, p.durability)),
            ("specials", self.specials != p.specials),
            ("shares", shares),
        ]
        .iter()
        .filter(|x| x.1)
        .map(|x| x.0)
        .collect())
    }

    /// The settings (`section.key=value`) a run is made with, others after them, which win.
    pub fn sets(&self, county: &str, others: Vec<String>) -> Result<Vec<String>, String> {
        self.check()?;
        let mut own = vec![];
        let mut keep = vec![];
        for what in self.changed(county)? {
            match what {
                "bite" => own.push(format!("infection.bite_infect_prob={:?}", self.bite)),
                "scratch" => own.push(format!("infection.scratch_carries={:?}", self.scratch)),
                "durability" => {
                    own.push(format!("{TOUGH}={:?}", self.durability));
                    keep.push(TOUGH.to_string());
                }
                "specials" => own.push(format!("specials.enabled={}", self.specials)),
                _ => {
                    for (k, x) in KINDS.iter().zip(self.shares) {
                        own.push(format!("specials.{}={x:?}", k.0));
                        // (how many are brutes is not the strain's anyway)
                        if k.0 != "brute" {
                            keep.push(format!("specials.{}", k.0));
                        }
                    }
                }
            }
        }
        if !keep.is_empty() {
            own.push(format!("strain.keep=[{}]", keep.join(", ")));
        }
        if self.origin != ORIGINS[0] {
            own.push(format!("run.origin={}", self.origin));
        }
        if self.morning {
            own.extend(MORNING.map(String::from));
        }
        severity::with(&self.severity, county, own.into_iter().chain(others).collect())
    }

    /// What comes with the named outbreak that no slider shows, each in a few words.
    fn besides(&self, county: &str) -> Result<Vec<String>, String> {
        let s = named(&self.severity)?;
        let mut all = vec![];
        let first = s.sets("infection.first_cases", county).unwrap_or(1.0);
        match self.origin.as_str() {
            "patient_zero" => all.push("one person carries it at first".into()),
            "county_line" => {} // (they come from elsewhere)
            SURPRISE => {}
            _ => all.push(format!("{first:.0} people carry it at first")),
        }
        let fast = strain::usual("zombies.pursue_mps", s.virulence_in(county));
        if fast > 1.05 {
            all.push(format!("the undead are {fast:.1}\u{d7} as fast"));
        }
        if let Some(day) = s.sets("recovery.guard_day", county) {
            all.push(format!("the Guard comes {day:.0} days after the alert"));
        }
        Ok(all)
    }

    /// For a screen, and for the notes beside a run: what they are, what they are called, and which
    /// were changed by hand.
    pub fn tell(&self, county: &str) -> Result<Value, String> {
        let changed = self.changed(county)?;
        let name = named(&self.severity)?.name;
        let shares: Map<String, Value> = KINDS.iter().zip(self.shares).map(|(k, x)| (k.0.into(), json!(x))).collect();
        Ok(json!({
            "severity": self.severity, "bite": self.bite, "scratch": self.scratch, "durability": self.durability,
            "specials": self.specials, "shares": shares, "standard": finer(self.standard()),
            "origin": self.origin, "morning": self.morning,
            "name": if changed.is_empty() { name } else { "Custom" }, "from": name, "changed": changed,
            "besides": self.besides(county)?,
        }))
    }
}
