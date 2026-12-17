//! Name tables and name drawing (B3b.1).
//!
//! The tables are compact UTF-8 text built at development time by
//! `tools/phase3/names/build_name_tables.py` from pinned public sources (2020 Census first and
//! last names; Texas SSA births by decade when available) plus a reviewed display supplement.
//! They are embedded in the binary: nothing is downloaded or read at runtime.
//!
//! A household draws a *naming tradition* (one of the six Census groups) only to weight which
//! names it draws. The tradition is never stored on a person and nothing outside this module
//! reads it: names must never set occupation, skills, behavior or survival.

use crate::error::Result;
use crate::rng::Generator;
use crate::{bail, Error};

pub const GIVEN_TSV: &str = include_str!("../../assets/names/given.tsv");
pub const SURNAMES_TSV: &str = include_str!("../../assets/names/surnames.tsv");
pub const SUPPLEMENT_TSV: &str = include_str!("../../assets/names/supplement.tsv");
pub const MANIFEST_JSON: &str = include_str!("../../assets/names/manifest.json");

/// The Census groups, in the column order of the tables.
pub const N_TRAD: usize = 6;
pub const TRAD_NAMES: [&str; N_TRAD] = ["white_nh", "black_nh", "aian_nh", "api_nh", "multi_nh", "hispanic"];
pub const HISPANIC: usize = 5;
pub const API: usize = 3;
/// Birth decades 1920 .. 2020 (1920 also holds everyone born earlier).
pub const N_DEC: usize = 11;
pub const FIRST_DECADE: i32 = 1920;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sex {
    Female,
    Male,
}

impl Sex {
    pub fn idx(self) -> usize {
        match self {
            Sex::Female => 0,
            Sex::Male => 1,
        }
    }
}

/// (tradition, sex, first name) -> compound forms with weights
type Compounds = Vec<(usize, Sex, String, Vec<(String, f64)>)>;

struct Accent {
    base: String,
    variant: String,
    trad: usize,
    p: f64,
}

/// The parsed tables with their sampling indexes.
pub struct NameTables {
    /// given names per sex: display form
    given: [Vec<String>; 2],
    /// cumulative weights [sex][decade][trad] over that sex's names
    given_cum: Vec<Vec<f64>>,
    surnames: Vec<String>,
    /// cumulative counts per tradition over the surnames
    sur_cum: [Vec<f64>; N_TRAD],
    accents: Vec<Accent>,
    /// (trad, sex, first) -> [(full, weight)]
    compounds: Compounds,
    nicks: Vec<(String, String)>,
    /// sha256 over the three tables, as stored in provenance
    pub checksum: String,
    /// "ssa_tx" when given names follow birth decades, "pending" when they do not yet
    pub cohorts: String,
}

fn trad_of(s: &str) -> Result<usize> {
    match s {
        "hispanic" => Ok(HISPANIC),
        "api" => Ok(API),
        _ => bail!("names supplement: unknown tradition {s:?}"),
    }
}

fn cum(w: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut t = 0.0;
    w.map(|x| {
        t += x;
        t
    })
    .collect()
}

/// Index drawn in proportion to the weights behind a cumulative table.
pub fn pick_cum(g: &mut Generator, c: &[f64]) -> Option<usize> {
    let total = *c.last()?;
    if total <= 0.0 {
        return None;
    }
    let u = g.random() * total;
    Some(c.partition_point(|&x| x <= u).min(c.len() - 1))
}

impl NameTables {
    /// The bundled tables.
    pub fn bundled() -> Result<Self> {
        let cohorts = serde_json::from_str::<serde_json::Value>(MANIFEST_JSON)
            .ok()
            .and_then(|m| m.get("cohorts").and_then(|c| c.as_str()).map(str::to_string))
            .unwrap_or_else(|| "pending".into());
        Self::parse(GIVEN_TSV, SURNAMES_TSV, SUPPLEMENT_TSV, &cohorts)
    }

    /// Tables from text in the bundled format (tests use small hand-made ones).
    pub fn parse(given: &str, surnames: &str, supplement: &str, cohorts: &str) -> Result<Self> {
        let mut names: [Vec<String>; 2] = [vec![], vec![]];
        let mut dec_w: [Vec<[f64; N_DEC]>; 2] = [vec![], vec![]];
        let mut shares: [Vec<[f64; N_TRAD]>; 2] = [vec![], vec![]];
        for (ln, line) in given.lines().enumerate() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 2 + N_DEC + N_TRAD {
                bail!("given names line {}: {} fields", ln + 1, f.len());
            }
            let s = match f[1] {
                "F" => 0,
                "M" => 1,
                x => bail!("given names line {}: sex {x:?}", ln + 1),
            };
            let num = |x: &str| x.parse::<f64>().map_err(|_| Error::new(format!("given names line {}: {x:?}", ln + 1)));
            let mut w = [0.0; N_DEC];
            for (d, x) in f[2..2 + N_DEC].iter().enumerate() {
                w[d] = num(x)?;
            }
            let mut sh = [0.0; N_TRAD];
            for (t, x) in f[2 + N_DEC..].iter().enumerate() {
                sh[t] = num(x)?;
            }
            names[s].push(f[0].to_string());
            dec_w[s].push(w);
            shares[s].push(sh);
        }
        let mut surn = vec![];
        let mut sc: Vec<[f64; N_TRAD]> = vec![];
        for (ln, line) in surnames.lines().enumerate() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 1 + N_TRAD {
                bail!("surnames line {}: {} fields", ln + 1, f.len());
            }
            let mut c = [0.0; N_TRAD];
            for (t, x) in f[1..].iter().enumerate() {
                c[t] = x.parse().map_err(|_| Error::new(format!("surnames line {}: {x:?}", ln + 1)))?;
            }
            surn.push(f[0].to_string());
            sc.push(c);
        }
        if names[0].is_empty() || names[1].is_empty() || surn.is_empty() {
            bail!("name tables need given names of both sexes and surnames");
        }
        // national share of each tradition, from the surname counts
        let mut prior = [0.0; N_TRAD];
        for c in &sc {
            for t in 0..N_TRAD {
                prior[t] += c[t];
            }
        }
        let tot: f64 = prior.iter().sum();
        for p in &mut prior {
            *p = (*p / tot).max(1e-9);
        }
        // P(name | sex, decade, trad) ∝ P(name | sex, decade) * P(trad | name) / P(trad)
        let mut given_cum = vec![];
        for s in 0..2 {
            for d in 0..N_DEC {
                for (t, pt) in prior.iter().enumerate() {
                    given_cum.push(cum(dec_w[s].iter().zip(&shares[s]).map(|(w, sh)| {
                        let st: f64 = sh.iter().sum();
                        let lift = if st > 0.0 { (sh[t] / st) / pt } else { 1.0 };
                        w[d] * lift
                    })));
                }
            }
        }
        let sur_cum = std::array::from_fn(|t| cum(sc.iter().map(|c| c[t])));
        let (mut accents, mut compounds, mut nicks) = (vec![], vec![], vec![]);
        let mut comp: Compounds = vec![];
        for (ln, line) in supplement.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            let bad = || Error::new(format!("names supplement line {}: {line:?}", ln + 1));
            match f[0] {
                "surname" | "given" => {} // applied when the tables were built
                "accent" if f.len() == 5 => accents.push(Accent {
                    base: f[1].into(),
                    variant: f[2].into(),
                    trad: trad_of(f[3])?,
                    p: f[4].parse().map_err(|_| bad())?,
                }),
                "compound" if f.len() == 6 => {
                    let (t, sex) = (trad_of(f[1])?, if f[2] == "F" { Sex::Female } else { Sex::Male });
                    let w: f64 = f[5].parse().map_err(|_| bad())?;
                    match comp.iter_mut().find(|c| c.0 == t && c.1 == sex && c.2 == f[3]) {
                        Some(c) => c.3.push((f[4].into(), w)),
                        None => comp.push((t, sex, f[3].into(), vec![(f[4].into(), w)])),
                    }
                }
                "nick" if f.len() == 3 => nicks.push((f[1].to_string(), f[2].to_string())),
                _ => return Err(bad()),
            }
        }
        compounds.append(&mut comp);
        let mut h = Vec::with_capacity(given.len() + surnames.len() + supplement.len() + 2);
        for part in [given, surnames, supplement] {
            h.extend_from_slice(part.as_bytes());
            h.push(0);
        }
        Ok(NameTables {
            given: names,
            given_cum,
            surnames: surn,
            sur_cum,
            accents,
            compounds,
            nicks,
            checksum: crate::sha256::hex(&h),
            cohorts: cohorts.to_string(),
        })
    }

    pub fn n_given(&self, sex: Sex) -> usize {
        self.given[sex.idx()].len()
    }

    pub fn n_surnames(&self) -> usize {
        self.surnames.len()
    }

    fn decade(birth_year: i32) -> usize {
        (((birth_year - FIRST_DECADE).max(0) / 10) as usize).min(N_DEC - 1)
    }

    /// The cumulative table for given names of `sex`, born in `birth_year`, tradition `trad`.
    fn gcum(&self, sex: Sex, birth_year: i32, trad: usize) -> &[f64] {
        &self.given_cum[(sex.idx() * N_DEC + Self::decade(birth_year)) * N_TRAD + trad]
    }

    /// Index of a given name drawn for this person.
    pub fn draw_given_idx(&self, g: &mut Generator, sex: Sex, birth_year: i32, trad: usize) -> usize {
        let c = self.gcum(sex, birth_year, trad);
        match pick_cum(g, c) {
            Some(i) => i,
            None => g.interval(self.given[sex.idx()].len() as u64 - 1) as usize,
        }
    }

    /// The next given name after `i` (wrapping) that has weight for this person, for the
    /// deterministic alternate when retries keep colliding.
    pub fn next_given_idx(&self, sex: Sex, birth_year: i32, trad: usize, i: usize) -> usize {
        let c = self.gcum(sex, birth_year, trad);
        let n = c.len();
        for k in 1..=n {
            let j = (i + k) % n;
            let w = c[j] - if j == 0 { 0.0 } else { c[j - 1] };
            if w > 0.0 {
                return j;
            }
        }
        (i + 1) % n
    }

    pub fn given_name(&self, sex: Sex, i: usize) -> &str {
        &self.given[sex.idx()][i]
    }

    /// A surname drawn for tradition `trad`.
    pub fn draw_surname(&self, g: &mut Generator, trad: usize) -> String {
        let i = pick_cum(g, &self.sur_cum[trad]).unwrap_or_else(|| g.interval(self.surnames.len() as u64 - 1) as usize);
        self.surnames[i].clone()
    }

    /// The spelling a person of tradition `trad` uses for `base` (one draw when a variant exists).
    pub fn spell(&self, g: &mut Generator, base: &str, trad: usize) -> String {
        match self.accents.iter().find(|a| a.base == base && a.trad == trad) {
            Some(a) if g.random() < a.p => a.variant.clone(),
            _ => base.to_string(),
        }
    }

    /// Compound given names starting with `first` for this tradition and sex.
    pub fn compounds(&self, trad: usize, sex: Sex, first: &str) -> Option<&[(String, f64)]> {
        self.compounds.iter().find(|c| c.0 == trad && c.1 == sex && c.2 == first).map(|c| c.3.as_slice())
    }

    pub fn nickname(&self, given: &str) -> Option<&str> {
        let base = strip_accents(given);
        self.nicks.iter().find(|(g, _)| *g == base).map(|(_, n)| n.as_str())
    }
}

/// Lower case, without accents, single spaces, hyphens and apostrophes as spaces: the key for
/// search and collision checks only. Display names are never normalised.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = true;
    for ch in strip_accents(s).chars() {
        let c = match ch {
            '-' | '\'' | '\u{2019}' | '.' => ' ',
            c => c,
        };
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.extend(c.to_lowercase());
            space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Latin letters with the accents the tables use, mapped to their base letters.
pub fn strip_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ạ' | 'ả' | 'ấ' | 'ầ' | 'ậ' | 'ă' | 'ắ' | 'ặ' => {
                'a'
            }
            'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' | 'Ạ' | 'Ả' => 'A',
            'é' | 'è' | 'ê' | 'ë' | 'ẹ' | 'ế' | 'ề' | 'ệ' | 'ể' => 'e',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' | 'ị' => 'i',
            'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ọ' | 'ố' | 'ồ' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ớ' | 'ờ' | 'ợ' => {
                'o'
            }
            'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'O',
            'ú' | 'ù' | 'û' | 'ü' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ứ' | 'ừ' | 'ự' => 'u',
            'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ý' | 'ỳ' | 'ỹ' | 'ỷ' | 'ỵ' => 'y',
            'ñ' => 'n',
            'Ñ' => 'N',
            'ç' => 'c',
            'đ' => 'd',
            'Đ' => 'D',
            'ễ' => 'e',
            'ữ' => 'u',
            'ẫ' | 'ẩ' => 'a',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_keeps_words_and_drops_accents() {
        assert_eq!(normalize("María  José"), "maria jose");
        assert_eq!(normalize("O\u{2019}Neal"), "o neal");
        assert_eq!(normalize("O'Neal"), normalize("O\u{2019}Neal"));
        assert_eq!(normalize("Nguyễn"), "nguyen");
        assert_eq!(normalize("García López"), "garcia lopez");
        assert_eq!(normalize("Smith-Jones"), "smith jones");
    }

    #[test]
    fn bundled_tables_parse_and_hold_unicode() {
        let t = NameTables::bundled().unwrap();
        assert!(t.n_given(Sex::Female) > 1000 && t.n_given(Sex::Male) > 1000);
        assert!(t.n_surnames() >= 5000);
        assert!(SUPPLEMENT_TSV.contains("Nguyễn") && SUPPLEMENT_TSV.contains("María José"));
        assert!(SURNAMES_TSV.lines().any(|l| l.starts_with("O'Neal\t")));
        assert!(SURNAMES_TSV.lines().any(|l| l.starts_with("De la Garza\t")));
        assert!(GIVEN_TSV.lines().any(|l| l.starts_with("DeShawn\t")));
        assert!(GIVEN_TSV.lines().any(|l| l.starts_with("Ximena\t")));
        // the manifest pins the exact table text
        let m: serde_json::Value = serde_json::from_str(MANIFEST_JSON).unwrap();
        assert_eq!(m["outputs"]["given.tsv"], crate::sha256::hex(GIVEN_TSV.as_bytes()));
        assert_eq!(m["outputs"]["surnames.tsv"], crate::sha256::hex(SURNAMES_TSV.as_bytes()));
        assert_eq!(m["sources"]["supplement"]["sha256"], crate::sha256::hex(SUPPLEMENT_TSV.as_bytes()));
    }
}
