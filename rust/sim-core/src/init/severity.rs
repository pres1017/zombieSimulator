//! How bad an outbreak a player asks for, by name: a few settings laid over the configuration.
//! The seed still gives every strain a character of its own, but one that stays near the name
//! (`strain.trait_noise`; without a name each trait strays three times as far).
//!
//! The same undead do far more harm where people live close together, so the strain is chosen by
//! county: what a name promises is how the outbreak goes. docs/outbreak-severity.md has the runs.

/// A named outbreak.
pub struct Severity {
    /// What a command line, an app or a run's notes call it.
    pub key: &'static str,
    pub name: &'static str,
    /// What the player is told to expect.
    pub about: &'static str,
    /// `strain.virulence`: 0 is the ordinary strain.
    virulence: f64,
    /// The same in Little Tallis (`small`), where most of the county is one town.
    in_a_town: f64,
    /// How many carry it at first in all of Navarro (57,200 people), where that is more than elsewhere: from
    /// 8, one Severe outbreak in eight went out by itself within the week, and from 16 none of twelve.
    in_all_of_navarro: Option<u32>,
    /// `section.key=value`, besides. Each begins with several who have been bitten: one alone may be
    /// put down within the hour, and that is the end of it (Phase 3G).
    sets: &'static [&'static str],
}

/// From the mildest to the worst.
pub const SEVERITIES: [Severity; 4] = [
    Severity {
        key: "contained",
        name: "Contained",
        about: "A bad week, put down before it spreads.",
        virulence: 0.5,
        in_a_town: 0.0,
        in_all_of_navarro: None,
        sets: &["infection.first_cases=6"],
    },
    Severity {
        key: "hard_won",
        name: "Hard-won",
        about: "It takes much of the county before the Guard comes in. Then those who are left take it back.",
        virulence: 2.5,
        in_a_town: 2.0,
        in_all_of_navarro: None,
        // (the rest of the state holds, so there is help to send)
        sets: &["infection.first_cases=8", "outside.presence=0", "recovery.guard_day=10"],
    },
    Severity {
        key: "severe",
        name: "Severe",
        about: "No help comes. Most are lost, and the dead keep the county.",
        virulence: 2.5,
        in_a_town: 2.25,
        in_all_of_navarro: Some(16),
        sets: &["infection.first_cases=8"],
    },
    Severity {
        key: "catastrophic",
        name: "Catastrophic",
        about: "The county falls within weeks.",
        virulence: 4.0,
        in_a_town: 4.0,
        in_all_of_navarro: Some(16),
        sets: &["infection.first_cases=12"],
    },
];

impl Severity {
    /// The strain's virulence in a county (the name of its configuration).
    pub(super) fn virulence_in(&self, county: &str) -> f64 {
        if county == "small" {
            self.in_a_town
        } else {
            self.virulence
        }
    }
}

impl Severity {
    /// The settings that come with it in a county.
    fn sets_in(&self, county: &str) -> Vec<String> {
        let first = self.in_all_of_navarro.filter(|_| county == "navarro");
        let own = self.sets.iter().map(ToString::to_string);
        own.chain(first.map(|n| format!("infection.first_cases={n}"))).collect()
    }

    /// One of them, if it sets that.
    pub(super) fn sets(&self, key: &str, county: &str) -> Option<f64> {
        let all = self.sets_in(county);
        all.iter().rev().find_map(|s| s.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
    }
}

/// The outbreak of that name.
pub fn of(key: &str) -> Option<&'static Severity> {
    SEVERITIES.iter().find(|s| s.key == key)
}

/// Its settings in a county (the name of its configuration), with others after them, which win.
pub fn with(key: &str, county: &str, sets: Vec<String>) -> Result<Vec<String>, String> {
    let s = of(key).ok_or_else(|| {
        let all: Vec<_> = SEVERITIES.iter().map(|s| s.key).collect();
        format!("no outbreak is called {key:?} (there are: {})", all.join(", "))
    })?;
    let v = s.virulence_in(county);
    let own = [format!("strain.virulence={v}"), "strain.trait_noise=0.35".into()];
    Ok(own.into_iter().chain(s.sets_in(county)).chain(sets).collect())
}
