//! The native companion of a tick-zero file: the population file (roster, weekly plans and
//! cast, B3b's versioned columns) plus the start's own facts under `start.v1.*` (one-off stays
//! in absolute ticks, patient zero, the outbreak note).

use serde_json::{json, Value};

use super::{Native, Stay};
use crate::bail;
use crate::error::{Error, Result};
use crate::fixture::Fixture;
use crate::pop::cast::Cast;
use crate::pop::sched::Schedule;
use crate::pop::Population;
use crate::state::codec::{Cols, Out};

pub const SCHEMA: &str = "start-native";
pub const VERSION: i64 = 1;

/// Encode the native companion.
pub fn encode(pop: &Population, sched: &Schedule, cast: &Cast, native: &Native, tickzero_sha256: &str) -> Vec<u8> {
    let mut out = Out::default();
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
        "patient_zero": native.patient_zero,
        "outbreak_note": native.outbreak_note,
        "tickzero_sha256": tickzero_sha256,
    });
    crate::pop::file::encode_extended(pop, Some(sched), Some(cast), None, vec![("start".into(), head)], out)
}

/// Read the native companion back: the population, plans and cast, and the start's facts.
pub fn decode(bytes: Vec<u8>) -> Result<(Population, Schedule, Cast, Native)> {
    let fx = Fixture::parse(bytes.clone())?;
    let head = fx.header.get("start").cloned().ok_or_else(|| Error::new("not a start companion (no start header)"))?;
    if head.get("schema").and_then(Value::as_str) != Some(SCHEMA)
        || head.get("version").and_then(Value::as_i64) != Some(VERSION)
    {
        bail!("start companion: unsupported schema or version");
    }
    let (pop, sched, cast) = crate::pop::file::decode_full(bytes)?;
    let (Some(sched), Some(cast)) = (sched, cast) else { bail!("start companion without plans or cast") };
    let mut c = Cols::new(&fx);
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
        .collect();
    let native = Native {
        version: head.get("start_version").and_then(Value::as_str).unwrap_or_default().to_string(),
        minute: head.get("minute").and_then(Value::as_u64).ok_or_else(|| Error::new("start: minute"))? as u32,
        stays,
        patient_zero: head.get("patient_zero").and_then(Value::as_u64).map(|x| x as u32),
        outbreak_note: head.get("outbreak_note").and_then(Value::as_str).unwrap_or_default().to_string(),
    };
    Ok((pop, sched, cast, native))
}
