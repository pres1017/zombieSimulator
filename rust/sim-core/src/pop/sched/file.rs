//! The schedule section of the population file (`schedule.v1.*`, keyed by person ID) and the
//! B1 columns it defines (`sim.H.job`, `sim.H.shift`, `sim.H.work`: i8, i8, i32 as frozen in
//! B1). Reading back gives exactly what was written.

use serde_json::{json, Value};

use super::{
    Activity, Block, Campus, CareKind, CareLink, Center, Doing, Job, Pattern, Place, Plan, Post, Role, SchedStats,
    Schedule, Unplaced,
};
use crate::error::Result;
use crate::pop::Population;
use crate::state::codec::{Codec, Cols, Out};
use crate::{bail, Error};

fn place_parts(p: Place) -> (i8, i32) {
    match p {
        Place::Home => (0, -1),
        Place::Building(b) => (1, b),
        Place::Mobile => (2, -1),
    }
}

fn place_from(k: i8, b: i32) -> Result<Place> {
    Ok(match k {
        0 => Place::Home,
        1 => Place::Building(b),
        2 => Place::Mobile,
        _ => bail!("place kind {k}"),
    })
}

pub fn stats_json(s: &SchedStats) -> Value {
    json!({
        "workers_target": s.workers_target,
        "sector_budget": s.sector_budget,
        "sector_shortfall": s.sector_shortfall,
        "sector_redistributed": s.sector_redistributed,
        "essential_absent": s.essential_absent,
        "essential_unmet": s.essential_unmet,
        "band_fallbacks": s.band_fallbacks,
        "split_siblings": s.split_siblings,
        "repairs_extended": s.repairs_extended,
        "repairs_center": s.repairs_center,
        "repairs_swap": s.repairs_swap,
        "repairs_backup": s.repairs_backup,
        "repairs_quit": s.repairs_quit,
        "backfills": s.backfills,
        "backfill_unfilled": s.backfill_unfilled,
        "unresolved_gaps": s.unresolved_gaps,
        "substitutes": s.substitutes,
        "center_evictions": s.center_evictions,
        "shortages": s.shortages,
    })
}

fn stats_from(v: &Value) -> SchedStats {
    let u = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    let a8 = |k: &str| {
        let mut o = [0u64; 8];
        if let Some(a) = v.get(k).and_then(Value::as_array) {
            for (x, y) in o.iter_mut().zip(a) {
                *x = y.as_u64().unwrap_or(0);
            }
        }
        o
    };
    let strs = |k: &str| {
        v.get(k)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    SchedStats {
        workers_target: u("workers_target"),
        sector_budget: a8("sector_budget"),
        sector_shortfall: a8("sector_shortfall"),
        sector_redistributed: a8("sector_redistributed"),
        essential_absent: strs("essential_absent"),
        essential_unmet: strs("essential_unmet"),
        band_fallbacks: u("band_fallbacks"),
        split_siblings: u("split_siblings"),
        repairs_extended: u("repairs_extended"),
        repairs_center: u("repairs_center"),
        repairs_swap: u("repairs_swap"),
        repairs_backup: u("repairs_backup"),
        repairs_quit: u("repairs_quit"),
        backfills: u("backfills"),
        backfill_unfilled: u("backfill_unfilled"),
        unresolved_gaps: u("unresolved_gaps"),
        substitutes: u("substitutes"),
        center_evictions: u("center_evictions"),
        shortages: strs("shortages"),
    }
}

/// The header entry for the schedule (logical: no timings).
pub fn header(s: &Schedule) -> Value {
    json!({
        "version": s.version,
        "profile": s.profile,
        "profile_hash": s.profile_hash,
        "water_plant": s.water_plant,
        "stats": stats_json(&s.stats),
        "role_codes": Role::ALL.iter().map(|r| r.name()).collect::<Vec<_>>(),
        "activity_codes": Activity::ALL.iter().map(|a| a.name()).collect::<Vec<_>>(),
        "doing_codes": Doing::ALL.iter().map(|d| d.name()).collect::<Vec<_>>(),
        "care_codes": CareKind::ALL.iter().map(|k| k.name()).collect::<Vec<_>>(),
        "legacy_job": Role::ALL.iter().map(|r| r.legacy_job()).collect::<Vec<_>>(),
        "sha256": hash(s),
    })
}

fn refs(v: &[String]) -> Vec<&String> {
    v.iter().collect()
}

/// Write the schedule columns.
pub fn put(out: &mut Out, pop: &Population, s: &Schedule) {
    let (job, shift, work) = s.b1_columns(pop);
    out.put("sim.H.job".into(), job);
    out.put("sim.H.shift".into(), shift);
    out.put("sim.H.work".into(), work);
    let p = &s.plans;
    out.put("schedule.v1.person.activity".into(), p.iter().map(|x| x.activity.code()).collect::<Vec<i8>>());
    out.put("schedule.v1.person.school".into(), p.iter().map(|x| x.school).collect::<Vec<i32>>());
    out.put(
        "schedule.v1.person.role".into(),
        p.iter().map(|x| x.job.as_ref().map_or(-1, |j| j.role.code())).collect::<Vec<i8>>(),
    );
    out.put(
        "schedule.v1.person.site".into(),
        p.iter().map(|x| x.job.as_ref().map_or(-1, |j| j.site)).collect::<Vec<i32>>(),
    );
    out.put(
        "schedule.v1.person.place".into(),
        p.iter().map(|x| x.job.as_ref().map_or(-1, |j| place_parts(j.place).0)).collect::<Vec<i8>>(),
    );
    out.put(
        "schedule.v1.person.days".into(),
        p.iter().map(|x| x.job.as_ref().map_or(0, |j| j.pattern.days)).collect::<Vec<u8>>(),
    );
    out.put(
        "schedule.v1.person.start".into(),
        p.iter().map(|x| x.job.as_ref().map_or(0, |j| j.pattern.start)).collect::<Vec<u16>>(),
    );
    out.put(
        "schedule.v1.person.len".into(),
        p.iter().map(|x| x.job.as_ref().map_or(0, |j| j.pattern.len)).collect::<Vec<u16>>(),
    );
    let blocks: Vec<(u32, Block)> =
        p.iter().enumerate().flat_map(|(i, x)| x.blocks.iter().map(move |b| (i as u32, *b))).collect();
    out.put("schedule.v1.block.person".into(), blocks.iter().map(|x| x.0).collect::<Vec<u32>>());
    out.put("schedule.v1.block.start".into(), blocks.iter().map(|x| x.1.start).collect::<Vec<u16>>());
    out.put("schedule.v1.block.len".into(), blocks.iter().map(|x| x.1.len).collect::<Vec<u16>>());
    out.put("schedule.v1.block.place".into(), blocks.iter().map(|x| place_parts(x.1.place).0).collect::<Vec<i8>>());
    out.put("schedule.v1.block.building".into(), blocks.iter().map(|x| place_parts(x.1.place).1).collect::<Vec<i32>>());
    out.put("schedule.v1.block.doing".into(), blocks.iter().map(|x| x.1.doing.code()).collect::<Vec<i8>>());
    let c = &s.care;
    out.put("schedule.v1.care.child".into(), c.iter().map(|l| l.child).collect::<Vec<u32>>());
    out.put("schedule.v1.care.start".into(), c.iter().map(|l| l.start).collect::<Vec<u16>>());
    out.put("schedule.v1.care.len".into(), c.iter().map(|l| l.len).collect::<Vec<u16>>());
    out.put("schedule.v1.care.carer".into(), c.iter().map(|l| l.carer).collect::<Vec<u32>>());
    out.put("schedule.v1.care.building".into(), c.iter().map(|l| l.building).collect::<Vec<i32>>());
    out.put("schedule.v1.care.kind".into(), c.iter().map(|l| l.kind.code()).collect::<Vec<i8>>());
    let k = &s.campuses;
    out.put("schedule.v1.campus.main".into(), k.iter().map(|x| x.main).collect::<Vec<i32>>());
    out.put("schedule.v1.campus.age_lo".into(), k.iter().map(|x| x.ages.0).collect::<Vec<u16>>());
    out.put("schedule.v1.campus.age_hi".into(), k.iter().map(|x| x.ages.1).collect::<Vec<u16>>());
    out.put("schedule.v1.campus.general".into(), k.iter().map(|x| x.general).collect::<Vec<bool>>());
    out.put("schedule.v1.campus.estimated".into(), k.iter().map(|x| x.estimated).collect::<Vec<bool>>());
    out.put("schedule.v1.campus.seats".into(), k.iter().map(|x| x.seats).collect::<Vec<u32>>());
    out.put("schedule.v1.campus.staff_space".into(), k.iter().map(|x| x.staff_space).collect::<Vec<u32>>());
    out.put("schedule.v1.campus.enrolled".into(), k.iter().map(|x| x.enrolled).collect::<Vec<u32>>());
    let names: Vec<String> = k.iter().map(|x| x.name.clone()).collect();
    String::encode(&refs(&names), out, "schedule.v1.campus.name");
    let exc: Vec<String> = k.iter().map(|x| x.excluded.clone().unwrap_or_default()).collect();
    String::encode(&refs(&exc), out, "schedule.v1.campus.excluded");
    out.put("schedule.v1.campus.has_excluded".into(), k.iter().map(|x| x.excluded.is_some()).collect::<Vec<bool>>());
    let bl: Vec<Vec<i64>> = k.iter().map(|x| x.buildings.iter().map(|&b| i64::from(b)).collect()).collect();
    <Vec<Vec<i64>>>::encode(&[&bl], out, "schedule.v1.campus.buildings");
    out.put("schedule.v1.center.building".into(), s.centers.iter().map(|x| x.building).collect::<Vec<i32>>());
    out.put("schedule.v1.center.seats".into(), s.centers.iter().map(|x| x.seats).collect::<Vec<u32>>());
    out.put("schedule.v1.center.enrolled".into(), s.centers.iter().map(|x| x.enrolled).collect::<Vec<u32>>());
    out.put("schedule.v1.unplaced.person".into(), s.unplaced.iter().map(|x| x.person).collect::<Vec<u32>>());
    let rs: Vec<String> = s.unplaced.iter().map(|x| x.reason.clone()).collect();
    String::encode(&refs(&rs), out, "schedule.v1.unplaced.reason");
    out.put("schedule.v1.override.person".into(), s.overrides.iter().map(|x| x.0).collect::<Vec<u32>>());
    out.put("schedule.v1.override.building".into(), s.overrides.iter().map(|x| x.1).collect::<Vec<i32>>());
    out.put("schedule.v1.override.start".into(), s.overrides.iter().map(|x| x.2).collect::<Vec<u16>>());
    out.put("schedule.v1.override.len".into(), s.overrides.iter().map(|x| x.3).collect::<Vec<u16>>());
    out.put("schedule.v1.backup.child".into(), s.backups.iter().map(|x| x.0).collect::<Vec<u32>>());
    out.put("schedule.v1.backup.adult".into(), s.backups.iter().map(|x| x.1).collect::<Vec<u32>>());
    let q = &s.posts;
    let pois: Vec<String> = q.iter().map(|x| x.poi.clone()).collect();
    String::encode(&refs(&pois), out, "schedule.v1.post.poi");
    out.put("schedule.v1.post.site".into(), q.iter().map(|x| x.site).collect::<Vec<i32>>());
    out.put("schedule.v1.post.role".into(), q.iter().map(|x| x.role.code()).collect::<Vec<i8>>());
    out.put("schedule.v1.post.start".into(), q.iter().map(|x| x.start).collect::<Vec<u16>>());
    out.put("schedule.v1.post.len".into(), q.iter().map(|x| x.len).collect::<Vec<u16>>());
    out.put("schedule.v1.post.need".into(), q.iter().map(|x| x.need).collect::<Vec<u32>>());
    out.put("schedule.v1.post.days".into(), q.iter().map(|x| x.days).collect::<Vec<u8>>());
}

/// Write a second schedule under its own prefix (the ordinary weekly plans next to a start
/// week's): `sim.H.*` becomes `{prefix}H.*`, `schedule.v1.*` becomes `{prefix}schedule.*`.
pub fn put_prefixed(out: &mut Out, pop: &Population, s: &Schedule, prefix: &str) {
    let mut tmp = Out::default();
    put(&mut tmp, pop, s);
    for (name, col) in tmp.cols {
        let name = match (name.strip_prefix("sim.H."), name.strip_prefix("schedule.v1.")) {
            (Some(r), _) => format!("{prefix}H.{r}"),
            (_, Some(r)) => format!("{prefix}schedule.{r}"),
            _ => format!("{prefix}{name}"),
        };
        out.cols.push((name, col));
    }
}

/// Read back a schedule written by [`put_prefixed`].
pub fn get_prefixed(fx: &dyn crate::state::codec::Source, head: &Value, n: usize, prefix: &str) -> Result<Schedule> {
    let (h, sc) = (format!("{prefix}H."), format!("{prefix}schedule."));
    let mut c = Cols::with_alias(fx, &[("sim.H.", h.as_str()), ("schedule.v1.", sc.as_str())]);
    get(&mut c, head, n)
}

/// Read the schedule columns back (`head`: the header's `schedule` entry).
pub fn get(c: &mut Cols, head: &Value, n: usize) -> Result<Schedule> {
    let _job: Vec<i8> = c.take("sim.H.job", Some(n))?;
    let _shift: Vec<i8> = c.take("sim.H.shift", Some(n))?;
    let _work: Vec<i32> = c.take("sim.H.work", Some(n))?;
    let act: Vec<i8> = c.take("schedule.v1.person.activity", Some(n))?;
    let school: Vec<i32> = c.take("schedule.v1.person.school", Some(n))?;
    let role: Vec<i8> = c.take("schedule.v1.person.role", Some(n))?;
    let site: Vec<i32> = c.take("schedule.v1.person.site", Some(n))?;
    let place: Vec<i8> = c.take("schedule.v1.person.place", Some(n))?;
    let days: Vec<u8> = c.take("schedule.v1.person.days", Some(n))?;
    let start: Vec<u16> = c.take("schedule.v1.person.start", Some(n))?;
    let len: Vec<u16> = c.take("schedule.v1.person.len", Some(n))?;
    let mut plans = Vec::with_capacity(n);
    for i in 0..n {
        let activity = Activity::from_code(act[i]).ok_or_else(|| Error::new(format!("activity code {}", act[i])))?;
        let job = if role[i] < 0 {
            None
        } else {
            Some(Job {
                role: Role::from_code(role[i]).ok_or_else(|| Error::new(format!("role code {}", role[i])))?,
                site: site[i],
                place: place_from(place[i], site[i])?,
                pattern: Pattern::new(days[i], start[i], len[i]),
            })
        };
        plans.push(Plan { activity, job, school: school[i], blocks: vec![] });
    }
    let bp: Vec<u32> = c.take("schedule.v1.block.person", None)?;
    let m = bp.len();
    let bs: Vec<u16> = c.take("schedule.v1.block.start", Some(m))?;
    let bl: Vec<u16> = c.take("schedule.v1.block.len", Some(m))?;
    let bk: Vec<i8> = c.take("schedule.v1.block.place", Some(m))?;
    let bb: Vec<i32> = c.take("schedule.v1.block.building", Some(m))?;
    let bd: Vec<i8> = c.take("schedule.v1.block.doing", Some(m))?;
    for i in 0..m {
        let p = plans.get_mut(bp[i] as usize).ok_or_else(|| Error::new(format!("block of person {}", bp[i])))?;
        p.blocks.push(Block {
            start: bs[i],
            len: bl[i],
            place: place_from(bk[i], bb[i])?,
            doing: Doing::from_code(bd[i]).ok_or_else(|| Error::new(format!("doing code {}", bd[i])))?,
        });
    }
    let cc: Vec<u32> = c.take("schedule.v1.care.child", None)?;
    let m = cc.len();
    let cs: Vec<u16> = c.take("schedule.v1.care.start", Some(m))?;
    let cl: Vec<u16> = c.take("schedule.v1.care.len", Some(m))?;
    let cr: Vec<u32> = c.take("schedule.v1.care.carer", Some(m))?;
    let cb: Vec<i32> = c.take("schedule.v1.care.building", Some(m))?;
    let ck: Vec<i8> = c.take("schedule.v1.care.kind", Some(m))?;
    let care = (0..m)
        .map(|i| {
            Ok(CareLink {
                child: cc[i],
                start: cs[i],
                len: cl[i],
                carer: cr[i],
                building: cb[i],
                kind: CareKind::from_code(ck[i]).ok_or_else(|| Error::new(format!("care code {}", ck[i])))?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let main: Vec<i32> = c.take("schedule.v1.campus.main", None)?;
    let k = main.len();
    let lo: Vec<u16> = c.take("schedule.v1.campus.age_lo", Some(k))?;
    let hi: Vec<u16> = c.take("schedule.v1.campus.age_hi", Some(k))?;
    let gen: Vec<bool> = c.take("schedule.v1.campus.general", Some(k))?;
    let est: Vec<bool> = c.take("schedule.v1.campus.estimated", Some(k))?;
    let seats: Vec<u32> = c.take("schedule.v1.campus.seats", Some(k))?;
    let space: Vec<u32> = c.take("schedule.v1.campus.staff_space", Some(k))?;
    let enr: Vec<u32> = c.take("schedule.v1.campus.enrolled", Some(k))?;
    let names = String::decode(c, "schedule.v1.campus.name", k)?;
    let exc = String::decode(c, "schedule.v1.campus.excluded", k)?;
    let has: Vec<bool> = c.take("schedule.v1.campus.has_excluded", Some(k))?;
    let blds = <Vec<Vec<i64>>>::decode(c, "schedule.v1.campus.buildings", 1)?.pop().unwrap();
    let campuses = (0..k)
        .map(|i| Campus {
            main: main[i],
            buildings: blds[i].iter().map(|&b| b as i32).collect(),
            name: names[i].clone(),
            ages: (lo[i], hi[i]),
            general: gen[i],
            seats: seats[i],
            staff_space: space[i],
            enrolled: enr[i],
            excluded: has[i].then(|| exc[i].clone()),
            estimated: est[i],
        })
        .collect();
    let cbld: Vec<i32> = c.take("schedule.v1.center.building", None)?;
    let cseat: Vec<u32> = c.take("schedule.v1.center.seats", Some(cbld.len()))?;
    let cenr: Vec<u32> = c.take("schedule.v1.center.enrolled", Some(cbld.len()))?;
    let centers = (0..cbld.len()).map(|i| Center { building: cbld[i], seats: cseat[i], enrolled: cenr[i] }).collect();
    let up: Vec<u32> = c.take("schedule.v1.unplaced.person", None)?;
    let ur = String::decode(c, "schedule.v1.unplaced.reason", up.len())?;
    let unplaced = up.iter().zip(ur).map(|(&person, reason)| Unplaced { person, reason }).collect();
    let op: Vec<u32> = c.take("schedule.v1.override.person", None)?;
    let ob: Vec<i32> = c.take("schedule.v1.override.building", Some(op.len()))?;
    let os: Vec<u16> = c.take("schedule.v1.override.start", Some(op.len()))?;
    let ol: Vec<u16> = c.take("schedule.v1.override.len", Some(op.len()))?;
    let bc: Vec<u32> = c.take("schedule.v1.backup.child", None)?;
    let ba: Vec<u32> = c.take("schedule.v1.backup.adult", Some(bc.len()))?;
    let qs: Vec<i32> = c.take("schedule.v1.post.site", None)?;
    let nq = qs.len();
    let qp = String::decode(c, "schedule.v1.post.poi", nq)?;
    let qr: Vec<i8> = c.take("schedule.v1.post.role", Some(nq))?;
    let qa: Vec<u16> = c.take("schedule.v1.post.start", Some(nq))?;
    let ql: Vec<u16> = c.take("schedule.v1.post.len", Some(nq))?;
    let qn: Vec<u32> = c.take("schedule.v1.post.need", Some(nq))?;
    let qd: Vec<u8> = c.take("schedule.v1.post.days", Some(nq))?;
    let mut posts = vec![];
    for i in 0..nq {
        posts.push(Post {
            poi: qp[i].clone(),
            site: qs[i],
            role: Role::from_code(qr[i]).ok_or_else(|| Error::new(format!("role code {}", qr[i])))?,
            start: qa[i],
            len: ql[i],
            need: qn[i],
            days: qd[i],
        });
    }
    let s = |k: &str| head.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    Ok(Schedule {
        version: s("version"),
        profile: s("profile"),
        profile_hash: s("profile_hash"),
        plans,
        care,
        campuses,
        centers,
        water_plant: head.get("water_plant").and_then(Value::as_i64).unwrap_or(-1) as i32,
        unplaced,
        overrides: (0..op.len()).map(|i| (op[i], ob[i], os[i], ol[i])).collect(),
        backups: bc.into_iter().zip(ba).collect(),
        posts,
        stats: stats_from(head.get("stats").unwrap_or(&Value::Null)),
    })
}

/// A digest of every logical fact in the schedule (for repeatability checks).
pub fn hash(s: &Schedule) -> String {
    let mut h: Vec<u8> = vec![];
    let mut put = |x: &[u8]| h.extend_from_slice(x);
    for p in &s.plans {
        put(&[p.activity.code() as u8]);
        put(&p.school.to_le_bytes());
        if let Some(j) = &p.job {
            put(&[j.role.code() as u8, place_parts(j.place).0 as u8, j.pattern.days]);
            put(&j.site.to_le_bytes());
            put(&j.pattern.start.to_le_bytes());
            put(&j.pattern.len.to_le_bytes());
        } else {
            put(&[255]);
        }
        put(&(p.blocks.len() as u32).to_le_bytes());
        for b in &p.blocks {
            let (k, bb) = place_parts(b.place);
            put(&b.start.to_le_bytes());
            put(&b.len.to_le_bytes());
            put(&[k as u8, b.doing.code() as u8]);
            put(&bb.to_le_bytes());
        }
    }
    for l in &s.care {
        put(&l.child.to_le_bytes());
        put(&l.start.to_le_bytes());
        put(&l.len.to_le_bytes());
        put(&l.carer.to_le_bytes());
        put(&l.building.to_le_bytes());
        put(&[l.kind.code() as u8]);
    }
    for c in &s.campuses {
        put(&c.main.to_le_bytes());
        put(&c.seats.to_le_bytes());
        put(&c.enrolled.to_le_bytes());
    }
    for c in &s.centers {
        put(&c.building.to_le_bytes());
        put(&c.enrolled.to_le_bytes());
    }
    for b in &s.backups {
        put(&b.0.to_le_bytes());
        put(&b.1.to_le_bytes());
    }
    for o in &s.overrides {
        put(&o.0.to_le_bytes());
        put(&o.1.to_le_bytes());
        put(&o.2.to_le_bytes());
        put(&o.3.to_le_bytes());
    }
    for q in &s.posts {
        put(q.poi.as_bytes());
        put(&q.site.to_le_bytes());
        put(&[q.role.code() as u8, q.days]);
        put(&q.start.to_le_bytes());
        put(&q.len.to_le_bytes());
        put(&q.need.to_le_bytes());
    }
    put(&s.water_plant.to_le_bytes());
    crate::sha256::hex(&h)
}
