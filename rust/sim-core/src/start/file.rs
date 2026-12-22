//! The native companion of a tick-zero file: the population file (roster, weekly plans and
//! cast, B3b's versioned columns) plus the start's own facts under `start.v1.*` (one-off stays
//! in absolute ticks, patient zero, the outbreak note, and the ordinary recurring week next to
//! the cast's start week with each exception's end, see [`super::week`]).

use serde_json::{json, Value};

use super::{Native, Stay};
use crate::bail;
use crate::error::{Error, Result};
use crate::fixture::Fixture;
use crate::pop::cast::Cast;
use crate::pop::sched::Schedule;
use crate::pop::Population;
use crate::state::codec::{Cols, Out, Source};

pub const SCHEMA: &str = "start-native";
pub const VERSION: i64 = 2;
/// prefix of the ordinary recurring week's columns (`{ORDINARY}H.*`, `{ORDINARY}schedule.*`)
pub const ORDINARY: &str = "start.v2.ordinary.";

/// Encode the native companion.
pub fn encode(pop: &Population, sched: &Schedule, cast: &Cast, native: &Native, tickzero_sha256: &str) -> Vec<u8> {
    let mut out = Out::default();
    crate::pop::sched::file::put_prefixed(&mut out, pop, &native.ordinary, ORDINARY);
    out.put("start.v2.until.person".into(), native.until.iter().map(|x| x.0).collect::<Vec<u32>>());
    out.put("start.v2.until.tick".into(), native.until.iter().map(|x| x.1).collect::<Vec<i64>>());
    let st = &native.stays;
    out.put("start.v1.stay.person".into(), st.iter().map(|s| s.person as i32).collect::<Vec<i32>>());
    out.put("start.v1.stay.building".into(), st.iter().map(|s| s.building).collect::<Vec<i32>>());
    out.put("start.v1.stay.admitted".into(), st.iter().map(|s| s.admitted).collect::<Vec<i64>>());
    out.put("start.v1.stay.discharged".into(), st.iter().map(|s| s.discharged).collect::<Vec<i64>>());
    let head = json!({
        "schema": SCHEMA,
        "version": VERSION,
        "start_version": native.version,
        "minute": native.minute,
        "dt_min": native.dt_min,
        "ordinary_schedule": crate::pop::sched::file::header(&native.ordinary),
        "patient_zero": native.patient_zero,
        "outbreak_note": native.outbreak_note,
        "tickzero_sha256": tickzero_sha256,
        "start_key": native.start_key,
    });
    crate::pop::file::encode_extended(pop, Some(sched), Some(cast), None, vec![("start".into(), head)], out)
}

/// Read the native companion back: the population, plans and cast, and the start's facts.
pub fn decode(bytes: Vec<u8>) -> Result<(Population, Schedule, Cast, Native)> {
    decode_linked(bytes).map(|(p, s, c, n, _)| (p, s, c, n))
}

/// [`decode`], also giving the SHA-256 of the tick-zero file the companion was written with
/// (the link a run checks before it follows these plans).
pub fn decode_linked(bytes: Vec<u8>) -> Result<(Population, Schedule, Cast, Native, String)> {
    let fx = Fixture::parse(bytes)?;
    decode_from(&fx.header, &fx)
}

/// [`decode_linked`] from a header and wherever its columns are.
pub fn decode_from(header: &Value, src: &dyn Source) -> Result<(Population, Schedule, Cast, Native, String)> {
    let head = header.get("start").cloned().ok_or_else(|| Error::new("not a start companion (no start header)"))?;
    if head.get("schema").and_then(Value::as_str) != Some(SCHEMA)
        || head.get("version").and_then(Value::as_i64) != Some(VERSION)
    {
        bail!("start companion: unsupported schema or version");
    }
    let (pop, sched, cast) = crate::pop::file::decode_from(header, src)?;
    let (Some(sched), Some(cast)) = (sched, cast) else { bail!("start companion without plans or cast") };
    let n = pop.n();
    let ohead = head.get("ordinary_schedule").ok_or_else(|| Error::new("start companion: no ordinary week"))?;
    let ordinary = crate::pop::sched::file::get_prefixed(src, ohead, n, ORDINARY)?;
    let mut c = Cols::new(src);
    let up: Vec<u32> = c.take("start.v2.until.person", None)?;
    let ut: Vec<i64> = c.take("start.v2.until.tick", Some(up.len()))?;
    if up.windows(2).any(|w| w[0] >= w[1]) || up.iter().any(|&p| p as usize >= n) {
        bail!("start companion: exception people not sorted, repeated or unknown");
    }
    let until = up.into_iter().zip(ut).collect();
    let person: Vec<i32> = c.take("start.v1.stay.person", None)?;
    let k = person.len();
    let building: Vec<i32> = c.take("start.v1.stay.building", Some(k))?;
    let admitted: Vec<i64> = c.take("start.v1.stay.admitted", Some(k))?;
    let discharged: Vec<i64> = c.take("start.v1.stay.discharged", Some(k))?;
    let stays = (0..k)
        .map(|i| Stay {
            person: person[i] as u32,
            building: building[i],
            admitted: admitted[i],
            discharged: discharged[i],
        })
        .collect::<Vec<Stay>>();
    if stays.windows(2).any(|w| (w[0].person, w[0].admitted) > (w[1].person, w[1].admitted)) {
        bail!("start companion: stays not sorted by person and admission");
    }
    let tz = head.get("tickzero_sha256").and_then(Value::as_str).unwrap_or_default().to_string();
    let native = Native {
        version: head.get("start_version").and_then(Value::as_str).unwrap_or_default().to_string(),
        minute: head.get("minute").and_then(Value::as_u64).ok_or_else(|| Error::new("start: minute"))? as u32,
        dt_min: head.get("dt_min").and_then(Value::as_f64).ok_or_else(|| Error::new("start: dt_min"))?,
        stays,
        ordinary,
        until,
        patient_zero: head.get("patient_zero").and_then(Value::as_u64).map(|x| x as u32),
        outbreak_note: head.get("outbreak_note").and_then(Value::as_str).unwrap_or_default().to_string(),
        start_key: head.get("start_key").and_then(Value::as_str).unwrap_or_default().to_string(),
    };
    Ok((pop, sched, cast, native, tz))
}
