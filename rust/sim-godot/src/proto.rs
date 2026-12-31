//! The Phase 3F prototype's side of `SimHost` (`sim_host::proto`): squares of the county as meshes,
//! and each frame's figures, cars and lights. The app before it uses none of this.

use std::sync::Arc;

use godot::classes::mesh::{ArrayCustomFormat, ArrayFormat, ArrayType, PrimitiveType};
use godot::classes::multi_mesh::TransformFormat;
use godot::classes::{ArrayMesh, MultiMesh};
use godot::obj::EngineBitfield;
use godot::prelude::*;
use sim_host::proto::chunk::{Chunk, Grain, Key, PLANT};
use sim_host::proto::face::{self, Faces, HOWS};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live, FLOATS, LIGHT};
use sim_host::proto::loader::Loader;
use sim_host::proto::mesh::Mesh;
use sim_host::proto::{build, folk, inside, models, staged, street};
use sim_host::{Kind, Map};

use crate::{kind, SimHost};

/// What the prototype knows beside the run.
pub struct Stage {
    map: Arc<Map>,
    land: Arc<Land>,
    pub live: Live,
    loader: Loader,
    /// ms: the slowest square yet, and all of them, and how many.
    made: (f32, f32, u32),
    /// The open floor as last handed over: which, how things stood, and from which side.
    drawn: Option<(u32, usize, inside::State, [bool; 4])>,
    /// ms that its mesh took.
    drew: f32,
    /// A made-up scene that is shown in place of the run.
    play: Option<staged::Play>,
}

impl Stage {
    /// The step of the staged scene that is shown.
    fn scene(&self) -> VarDictionary {
        let Some(p) = &self.play else { return VarDictionary::new() };
        let s = p.step();
        vdict! {
            "b" => i64::from(p.scene.b), "hour" => s.hour.unwrap_or(p.scene.hour), "open" => p.scene.open, "text" => s.text.as_str(), "holds" => s.holds,
            "lasts" => staged::PACE, "step" => p.at as i64, "steps" => p.scene.steps.len() as i64,
            "at" => Vector2::new(s.at.0, -s.at.1), "close" => s.close,
        }
    }
}

fn v3(a: &[[f32; 3]]) -> PackedVector3Array {
    a.iter().map(|p| Vector3::new(p[0], p[1], p[2])).collect()
}

fn v2(a: &[[f32; 2]]) -> PackedVector2Array {
    a.iter().map(|p| Vector2::new(p[0], p[1])).collect()
}

/// So many corners go into one surface at most: a large building is handed over in pieces, and Godot needs
/// only two bytes to number them.
const PIECE: u32 = 60_000;

fn mesh(m: &Mesh) -> Option<Gd<ArrayMesh>> {
    if m.is_empty() {
        return None;
    }
    let mut out = ArrayMesh::new_gd();
    let flags = ArrayFormat::from_ord((ArrayCustomFormat::RGBA_FLOAT.ord() as u64) << ArrayFormat::CUSTOM0_SHIFT.ord());
    let mut rest = m.idx.as_slice();
    while !rest.is_empty() {
        // as many triangles as reach over no more corners than that
        let (mut lo, mut hi, mut n) = (u32::MAX, 0, 0);
        for t in rest.as_chunks::<3>().0 {
            let (a, b) = t.iter().fold((lo, hi), |(a, b), &i| (a.min(i as u32), b.max(i as u32)));
            if n > 0 && b - a >= PIECE {
                break;
            }
            (lo, hi, n) = (a, b, n + 3);
        }
        if n == 0 {
            break;
        }
        let r = lo as usize..hi as usize + 1;
        let idx: PackedInt32Array = rest[..n].iter().map(|&i| i - lo as i32).collect();
        rest = &rest[n..];
        let mut a = VarArray::new();
        a.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
        let mut set = |t: ArrayType, v: Variant| a.set(t.ord() as usize, &v);
        set(ArrayType::VERTEX, v3(&m.pos[r.clone()]).to_variant());
        set(ArrayType::NORMAL, v3(&m.nrm[r.clone()]).to_variant());
        let col = m.col[r.clone()].iter().map(|c| Color::from_rgba(c[0], c[1], c[2], c[3]));
        set(ArrayType::COLOR, col.collect::<PackedColorArray>().to_variant());
        set(ArrayType::TEX_UV, v2(&m.uv[r.clone()]).to_variant());
        set(ArrayType::TEX_UV2, v2(&m.bay[r.clone()]).to_variant());
        set(ArrayType::CUSTOM0, m.what[r].iter().flatten().copied().collect::<PackedFloat32Array>().to_variant());
        set(ArrayType::INDEX, idx.to_variant());
        out.add_surface_from_arrays_ex(PrimitiveType::TRIANGLES, &a).flags(flags).done();
    }
    Some(out)
}

fn lines(w: &[[f32; 3]]) -> Option<Gd<ArrayMesh>> {
    if w.is_empty() {
        return None;
    }
    let mut a = VarArray::new();
    a.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
    a.set(ArrayType::VERTEX.ord() as usize, &v3(w).to_variant());
    let mut out = ArrayMesh::new_gd();
    out.add_surface_from_arrays(PrimitiveType::LINES, &a);
    Some(out)
}

fn plants(p: &[f32]) -> Option<Gd<MultiMesh>> {
    if p.is_empty() {
        return None;
    }
    let mut buffer = Vec::with_capacity(p.len() / PLANT * FLOATS);
    for q in p.as_chunks::<PLANT>().0 {
        let h = q[3];
        buffer.extend_from_slice(&[
            h, 0.0, 0.0, q[0], 0.0, h, 0.0, q[1], 0.0, 0.0, h, q[2], 1.0, 1.0, 1.0, 1.0, q[4], q[5], q[6], q[7],
        ]);
    }
    let mut m = figures();
    m.set_instance_count((p.len() / PLANT) as i32);
    m.set_buffer(&PackedFloat32Array::from(buffer));
    Some(m)
}

fn figures() -> Gd<MultiMesh> {
    let mut m = MultiMesh::new_gd();
    m.set_transform_format(TransformFormat::TRANSFORM_3D);
    m.set_use_colors(true);
    m.set_use_custom_data(true);
    m
}

fn fill(m: &mut Gd<MultiMesh>, buffer: &mut Vec<f32>, each: usize) {
    let n = buffer.len() / each;
    let mut room = m.get_instance_count().max(0) as usize;
    if n > room || n * 8 < room {
        room = n.next_power_of_two().max(64);
        if room != m.get_instance_count() as usize {
            m.set_instance_count(room as i32);
        }
    }
    if n > 0 {
        buffer.resize(room * each, 0.0);
        m.set_buffer(&PackedFloat32Array::from(buffer.as_slice()));
    }
    m.set_visible_instance_count(n as i32);
}

fn key(i: i64, j: i64, near: bool) -> Key {
    Key { i: i as i32, j: j as i32, grain: if near { Grain::Near } else { Grain::Far } }
}

#[godot_api(secondary)]
impl SimHost {
    /// Make ready to show the county as a place. Whether it is.
    #[func]
    fn stage_up(&mut self, refined: bool) -> bool {
        if self.stage.as_ref().is_none_or(|s| s.land.refined != refined) {
            // (another land under the same run: it goes on from where the picture was, unless a scene was on)
            let was = self.stage.take().filter(|s| s.play.is_none()).map(|mut s| s.live.between());
            let Some(map) = self.scene.as_ref().map(|s| s.map().clone()) else { return false };
            let land = Arc::new(Land::of(&map, refined));
            let mut live = Live::new(map.clone(), land.clone());
            live.dev = self.dev;
            match (was, self.scene.as_ref().and_then(|s| s.now())) {
                (Some(w), _) => live.go_on(w),
                (None, Some(s)) => live.take(s.clone()),
                _ => {}
            }
            self.stage = Some(Stage {
                loader: Loader::new(map.clone(), land.clone()),
                map,
                land,
                live,
                made: (0.0, 0.0, 0),
                drawn: None,
                drew: 0.0,
                play: None,
            });
        }
        true
    }

    /// What grows where (`proto::land::cover`), a byte each, from the northernmost row.
    #[func]
    fn stage_cover(&self) -> VarDictionary {
        let Some(s) = &self.stage else { return VarDictionary::new() };
        let l = &s.land;
        let rows: Vec<u8> = l.cover.chunks(l.nx).rev().flatten().map(|c| c * 32).collect();
        vdict! { "size" => Vector2i::new(l.nx as i32, l.ny as i32), "cell" => sim_host::proto::land::CELL, "bytes" => &PackedByteArray::from(rows) }
    }

    #[func]
    fn stage_palette(&self) -> PackedColorArray {
        folk::palette().iter().map(|c| Color::from_rgb(c[0], c[1], c[2])).collect()
    }

    /// All the county's roads, for looking from far away.
    #[func]
    fn stage_roads(&self) -> Option<Gd<ArrayMesh>> {
        mesh(&sim_host::proto::chunk::network(&self.stage.as_ref()?.map))
    }

    /// Every kind of vehicle, by number.
    #[func]
    fn stage_vehicles(&self, fine: bool) -> Array<Gd<ArrayMesh>> {
        (0..models::VEHICLES.len()).filter_map(|k| mesh(&models::vehicle(k, fine))).collect()
    }

    /// m along a square's side.
    #[func]
    fn stage_square(&self, near: bool) -> f64 {
        if near { Grain::Near } else { Grain::Far }.size().into()
    }

    /// The squares that the screen lacks, the most wanted first, in place of those said before:
    /// three numbers each, across, up, and 1 for a fine one.
    #[func]
    fn stage_want(&mut self, squares: PackedInt32Array) {
        let Some(s) = &mut self.stage else { return };
        let keys: Vec<Key> =
            squares.as_slice().as_chunks::<3>().0.iter().map(|q| key(q[0].into(), q[1].into(), q[2] != 0)).collect();
        s.loader.want(&keys);
    }

    /// A square that is ready, or an empty dictionary.
    #[func]
    fn stage_got(&mut self) -> VarDictionary {
        let Some(s) = &mut self.stage else { return VarDictionary::new() };
        let Some((k, c, ms)) = s.loader.take() else { return VarDictionary::new() };
        s.made = (s.made.0.max(ms), s.made.1 + ms, s.made.2 + 1);
        let Chunk { x, y, ground, solid, dark, wires, plants: p, lamps, fences } = c;
        s.live.lamps.insert(k, lamps);
        s.live.fences.insert(k, fences);
        let mut d = vdict! {
            "i" => k.i, "j" => k.j, "near" => k.grain == Grain::Near, "at" => Vector3::new(x, 0.0, -y),
            "corners" => (ground.pos.len() + solid.pos.len()) as i64,
        };
        d.set("ground", &mesh(&ground).to_variant());
        d.set("solid", &mesh(&solid).to_variant());
        d.set("dark", &mesh(&dark).to_variant());
        d.set("wires", &lines(&wires).to_variant());
        d.set("plants", &plants(&p).to_variant());
        d
    }

    /// A square has been let go of.
    #[func]
    fn stage_drop(&mut self, i: i64, j: i64, near: bool) {
        self.stage.iter_mut().for_each(|s| {
            s.live.lamps.remove(&key(i, j, near));
            s.live.fences.remove(&key(i, j, near));
        });
    }

    /// Squares waited for, made, and what they took (ms: longest, mean).
    #[func]
    fn stage_made(&self) -> Vector4 {
        self.stage.as_ref().map_or(Vector4::ZERO, |s| {
            Vector4::new(s.loader.waiting() as f32, s.made.2 as f32, s.made.0, s.made.1 / s.made.2.max(1) as f32)
        })
    }

    /// Four bytes a building (`Live::states`), then zeros to fill a picture of this many.
    #[func]
    fn stage_states(&self, pixels: i64) -> PackedByteArray {
        let Some(s) = &self.stage else { return PackedByteArray::new() };
        let mut v = s.live.states();
        v.resize(pixels.max(0) as usize * 4, 0);
        PackedByteArray::from(v)
    }

    /// Who and what is in view, written into `figures`, `lights` and `cars` (one for each kind).
    /// `view`: the ground in view, south down. `how`: pixels to the meter, the camera's turn,
    /// seconds of play, how much it is night. `lasts`: seconds that a tick is shown. Gives back how many of each were drawn.
    #[func]
    #[allow(clippy::too_many_arguments)]
    fn stage_draw(
        &mut self,
        view: Rect2,
        how: Vector4,
        hour: f64,
        lasts: f64,
        mut figures: Gd<MultiMesh>,
        mut lights: Gd<MultiMesh>,
        cars: Array<Gd<MultiMesh>>,
        mut contacts: Gd<MultiMesh>,
    ) -> PackedInt32Array {
        let Some(s) = &mut self.stage else { return PackedInt32Array::new() };
        let (a, b) = (view.position, view.end());
        let e = Eye {
            x0: a.x,
            y0: -b.y,
            x1: b.x,
            y1: -a.y,
            ppm: how.x,
            yaw: how.y,
            time: how.z,
            night: how.w,
            hour: hour as f32,
            lasts: lasts as f32,
        };
        s.live.frame(e);
        fill(&mut figures, &mut s.live.figures, FLOATS);
        fill(&mut lights, &mut s.live.lights, LIGHT);
        for (k, mut m) in cars.iter_shared().enumerate() {
            fill(&mut m, &mut s.live.cars[k], FLOATS);
        }
        fill(&mut contacts, &mut s.live.contacts, FLOATS);
        let d = s.live.shown;
        [d.people, d.undead, d.bodies, d.cars, d.lights, d.left_out].iter().map(|&n| n as i32).collect()
    }

    /// Whom the player wants to make out: the undead, the special ones among them, the living.
    #[func]
    fn stage_make_out(&mut self, undead: bool, special: bool, living: bool) {
        if let Some(s) = &mut self.stage {
            s.live.made_out = [undead, special, living];
        }
    }

    /// People and the undead as bodies, by figure, in the view of the last `stage_draw`.
    #[func]
    fn stage_bodies(&mut self, bodies: Array<Gd<MultiMesh>>) -> i32 {
        let Some(s) = &mut self.stage else { return 0 };
        let mut n = 0;
        for (k, mut m) in bodies.iter_shared().enumerate() {
            n += s.live.bodies[k].len() / FLOATS;
            fill(&mut m, &mut s.live.bodies[k], FLOATS);
        }
        n as i32
    }

    /// The light about them, in the view of the last `stage_draw`. How many have it.
    #[func]
    fn stage_glows(&mut self, mut glows: Gd<MultiMesh>) -> i32 {
        let Some(s) = &mut self.stage else { return 0 };
        let n = s.live.glows.len() / FLOATS;
        fill(&mut glows, &mut s.live.glows, FLOATS);
        n as i32
    }

    /// Everything that lies or stands about (`models::thing`), by number.
    #[func]
    fn stage_things(&self) -> Array<Gd<ArrayMesh>> {
        (0..models::THINGS).filter_map(|k| mesh(&models::thing(k))).collect()
    }

    /// What the outbreak has left on the ground in the view of the last `stage_draw`. Gives back how many
    /// of each were drawn, how many left out, and how many are yet to be made ready.
    #[func]
    fn stage_marks(
        &mut self,
        mut decals: Gd<MultiMesh>,
        mut weeds: Gd<MultiMesh>,
        mut puffs: Gd<MultiMesh>,
        things: Array<Gd<MultiMesh>>,
    ) -> PackedInt32Array {
        let Some(s) = &mut self.stage else { return PackedInt32Array::new() };
        let halos = std::mem::take(&mut s.live.halos);
        let d = &mut s.live.scars_mut().drawn;
        d.puffs.extend(halos);
        let mut n = [&d.decals, &d.weeds, &d.puffs].map(|v| (v.len() / FLOATS) as i32).to_vec();
        n.push(d.things.iter().map(|v| (v.len() / FLOATS) as i32).sum());
        n.extend([d.left_out as i32, d.waiting as i32]);
        fill(&mut decals, &mut d.decals, FLOATS);
        fill(&mut weeds, &mut d.weeds, FLOATS);
        fill(&mut puffs, &mut d.puffs, FLOATS);
        for (k, mut m) in things.iter_shared().enumerate() {
            fill(&mut m, &mut d.things[k], FLOATS);
        }
        n.into_iter().collect()
    }

    /// Where most has happened: `[where, how many died there, buildings broken into, what stands there or ""]`.
    #[func]
    fn stage_worst(&self, most: i64) -> VarArray {
        let Some(s) = &self.stage else { return VarArray::new() };
        let all = s.live.scars().worst(most.clamp(0, 20) as usize).into_iter();
        all.map(|(p, a, b)| {
            varray![Vector2::new(p.0, -p.1), a as i64, b as i64, s.live.scars().landmark(p)].to_variant()
        })
        .collect()
    }

    /// Bytes that the marks take.
    #[func]
    fn stage_marks_bytes(&self) -> i64 {
        self.stage.as_ref().map_or(0, |s| s.live.scars().bytes() as i64)
    }

    /// What was touched. `at`: the ground under the finger; `up`: how that place moves for each
    /// meter one goes up along the line of sight. Kind and number as `at` gives them.
    #[func]
    fn stage_touch(&self, at: Vector2, up: Vector2, reach: f64) -> Vector2i {
        let Some(s) = &self.stage else { return Vector2i::new(-1, -1) };
        let p = |h: f32| ((at.x + up.x * h), -(at.y + up.y * h));
        // (one touches the middle of someone, and that is not where their feet are)
        if let Some((k, id)) = s.live.touch(p(0.8), (up.x, -up.y), reach as f32) {
            return Vector2i::new(k as i32, id as i32);
        }
        // from above down: the first building whose roof or wall is there
        for h in (0..=40).rev().map(|h| h as f32 * 0.5) {
            let (x, y) = p(h);
            if let Some(b) = s.land.house_at(x, y, 0.0).filter(|b| h < 1.2 || s.live.inside.building() != Some(*b)) {
                if build::top(&s.map.houses[b as usize], s.map.floors[b as usize]) >= h {
                    return Vector2i::new(Kind::Building as i32, b as i32);
                }
            }
        }
        Vector2i::new(-1, -1)
    }

    /// Where someone or something is: x, how high, z, and the building (0 on), -1 outdoors or
    /// -2 - the car they are in. Not finite if nowhere.
    #[func]
    fn stage_place(&self, what: i64, id: i64) -> Vector4 {
        let none = Vector4::new(f32::NAN, 0.0, f32::NAN, -1.0);
        let Some((s, k)) = self.stage.as_ref().zip(kind(what)) else { return none };
        let Some(((x, y), at)) = s.live.place(k, id) else { return none };
        let high = usize::try_from(at).ok().and_then(|b| s.map.houses.get(b).map(|h| build::top(h, s.map.floors[b])));
        let high = s.live.high(k, id).map(|y| y + 1.8).or(high);
        Vector4::new(x, high.unwrap_or(if k == Kind::Town { 0.0 } else { 1.8 }), -y, at as f32)
    }

    /// Take the roof off a building, down to this floor (0 the ground); -1 for none.
    #[func]
    fn stage_open(&mut self, building: i64, floor: i64) {
        let Some(s) = &mut self.stage else { return };
        let b = u32::try_from(building).ok().map(|b| (b, floor.clamp(0, 100) as i8));
        s.live.inside.open(&s.map, &s.land, b);
        if s.live.inside.plan.is_none() {
            s.drawn = None;
        }
    }

    /// The open floor if it looks otherwise than when last asked: the mesh, where it goes, how high its
    /// walls are cut, the floor, how many there are, how large the building is.
    #[func]
    fn stage_inside(&mut self, yaw: f64) -> VarDictionary {
        let Some(s) = &mut self.stage else { return VarDictionary::new() };
        let Some(p) = s.live.inside.plan.clone() else { return VarDictionary::new() };
        let (floor, behind) = (s.live.inside.floor, inside::behind(&p, yaw as f32));
        let now = Some((p.b, floor, s.live.inside.state.clone(), behind));
        if s.drawn == now {
            return VarDictionary::new();
        }
        let t = std::time::Instant::now();
        let m = inside::draw(&p, floor, &s.live.inside.state, behind, s.land.refined);
        s.drew = t.elapsed().as_secs_f32() * 1e3;
        s.drawn = now;
        let mut d = vdict! {
            "b" => p.b as i64, "floor" => floor as i64, "floors" => p.storeys.len() as i64,
            "at" => Vector3::new(p.lot.x, 0.0, -p.lot.y), "cut" => p.level(floor) + inside::LOW,
            "size" => Vector2::new(p.lot.w, p.lot.d), "level" => p.level(floor),
        };
        d.set("mesh", &mesh(&m).to_variant());
        d
    }

    /// What can be heard around a place since the last call (`Live::heard`), y down as on the screen's ground.
    #[func]
    fn stage_heard(&mut self, x: f64, z: f64, reach: f64) -> PackedFloat32Array {
        let Some(s) = &mut self.stage else { return PackedFloat32Array::new() };
        PackedFloat32Array::from(s.live.heard((x as f32, -z as f32), reach as f32).as_slice())
    }

    /// Minutes since it rained, or -1 (`Live::rain`).
    #[func]
    fn stage_rain(&self) -> f64 {
        self.stage.as_ref().and_then(|s| s.live.rain()).map_or(-1.0, f64::from)
    }

    /// How the place fares by its homes, 1 to 0, or -1 where nobody ever lived (`Live::life`).
    #[func]
    fn stage_life(&self, at: Vector2) -> f64 {
        self.stage.as_ref().and_then(|s| s.live.life((at.x, -at.y))).map_or(-1.0, f64::from)
    }

    /// The look of Phase 5, or the one before it (`Live::era`).
    #[func]
    fn stage_era(&mut self, on: bool) {
        if let Some(s) = &mut self.stage {
            s.live.era = on;
        }
    }

    /// The middle of a building's front, and which way it looks.
    #[func]
    fn stage_front(&self, building: i64) -> Vector4 {
        let lot = self.stage.as_ref().zip(usize::try_from(building).ok()).and_then(|(s, b)| s.land.lots.get(b));
        lot.map_or(Vector4::ZERO, |l| {
            let (s, c) = l.angle.sin_cos();
            Vector4::new(l.x + s * l.d / 2.0, -(l.y - c * l.d / 2.0), s, c)
        })
    }

    /// Along a building's front, and to its back, m.
    #[func]
    fn stage_size(&self, building: i64) -> Vector2 {
        let lot = self.stage.as_ref().zip(usize::try_from(building).ok()).and_then(|(s, b)| s.land.lots.get(b));
        lot.map_or(Vector2::ZERO, |l| Vector2::new(l.w, l.d))
    }

    /// How many of the undead are within `reach` m of somebody and how near the nearest is, as far as
    /// one can see by now (`Live::beset`).
    #[func]
    fn stage_near(&self, person: i64, reach: f64) -> Vector2 {
        let (n, near) = self.stage.as_ref().map_or((0, f32::INFINITY), |s| s.live.beset(person, reach as f32));
        Vector2::new(n as f32, near)
    }

    /// What belongs in the picture with somebody, the most needed first (`Live::scene`): x and z of each, and
    /// before them how many are there for the danger.
    #[func]
    fn stage_scene(&self, person: i64, with: PackedInt32Array) -> PackedVector2Array {
        let Some(s) = &self.stage else { return PackedVector2Array::new() };
        let with: Vec<i64> = with.as_slice().iter().map(|&q| q.into()).collect();
        let (danger, of) = s.live.scene(person, &with);
        std::iter::once(Vector2::new(danger as f32, 0.0)).chain(of.iter().map(|p| Vector2::new(p.0, -p.1))).collect()
    }

    /// Whether somebody is in a fight that goes on.
    #[func]
    fn stage_fights(&self, person: i64) -> bool {
        let who = u32::try_from(person).ok().map(|p| (false, p));
        self.stage.as_ref().zip(who).is_some_and(|(s, w)| s.live.fights().busy(w))
    }

    /// The floor somebody is on, as the engine has it; -1 out of doors.
    #[func]
    fn stage_floor(&self, what: i64, id: i64) -> i64 {
        let Some((s, k)) = self.stage.as_ref().zip(kind(what)) else { return -1 };
        s.live.floor(k, id).map_or(-1, i64::from)
    }

    /// Whether somebody is still where they were (0), on the way (1) or where the last tick has them (2).
    #[func]
    fn stage_going(&self, what: i64, id: i64) -> i64 {
        let Some((s, k)) = self.stage.as_ref().zip(kind(what)) else { return 2 };
        s.live.going(k, id)
    }

    /// The building to be open for whoever is followed, or -1 (`Live::about`).
    #[func]
    fn stage_about(&self, what: i64, id: i64) -> i64 {
        let Some((s, k)) = self.stage.as_ref().zip(kind(what)) else { return -1 };
        s.live.about(k, id).map_or(-1, i64::from)
    }

    /// Buildings worth a look inside: `[what, number]` each.
    #[func]
    fn stage_examples(&self) -> VarArray {
        let Some(s) = &self.stage else { return VarArray::new() };
        staged::examples(&s.map, &s.land).into_iter().map(|(n, b)| varray![n, i64::from(b)].to_variant()).collect()
    }

    /// What the staged scenes are called: those indoors, then the last [`stage_streets`], out of doors.
    #[func]
    fn stage_scenes(&self) -> PackedStringArray {
        staged::SCENES.iter().chain(&street::STREETS).map(|s| GString::from(*s)).collect()
    }

    /// How many of the last of them show a street from one place.
    #[func]
    fn stage_streets(&self) -> i64 {
        street::STREETS.len() as i64
    }

    /// Show one of them in place of the run, which goes on standing as it stands. Empty if this county
    /// has no building for it.
    #[func]
    fn stage_play(&mut self, which: i64) -> VarDictionary {
        self.stage_end();
        let Some(s) = &mut self.stage else { return VarDictionary::new() };
        let (Ok(which), Some(now)) = (usize::try_from(which), s.live.now().cloned()) else {
            return VarDictionary::new();
        };
        let made = match which.checked_sub(staged::SCENES.len()) {
            None => staged::scene(&s.map, &s.land, &now, which),
            Some(k) => street::scene(&s.map, &s.land, &now, k),
        };
        let Some(made) = made else { return VarDictionary::new() };
        s.play = Some(staged::Play::begin(made, &mut s.live));
        s.drawn = None;
        s.scene()
    }

    /// The scene's next step; empty when that was the last.
    #[func]
    fn stage_next(&mut self) -> VarDictionary {
        let Some(s) = &mut self.stage else { return VarDictionary::new() };
        let more = s.play.as_mut().is_some_and(|p| p.next(&mut s.live));
        if more {
            s.scene()
        } else {
            VarDictionary::new()
        }
    }

    /// One of its steps, by number, at once.
    #[func]
    fn stage_step(&mut self, at: i64) -> VarDictionary {
        let Some(s) = &mut self.stage else { return VarDictionary::new() };
        let Some(p) = &mut s.play else { return VarDictionary::new() };
        p.jump(at.max(0) as usize, &mut s.live);
        s.drawn = None;
        s.scene()
    }

    /// Back to the run.
    #[func]
    fn stage_end(&mut self) {
        let real = self.scene.as_ref().and_then(|s| s.now()).cloned();
        if let Some(s) = &mut self.stage {
            if let Some(p) = s.play.take() {
                p.end(&mut s.live, real);
                s.drawn = None;
            }
        }
    }

    /// What the last plan and the last mesh of a building took, ms, and the bytes of the plans kept.
    #[func]
    fn stage_inside_cost(&self) -> Vector3 {
        self.stage
            .as_ref()
            .map_or(Vector3::ZERO, |s| Vector3::new(s.live.inside.took, s.drew, s.live.inside.bytes() as f32))
    }

    /// The chosen one as last drawn: which picture of `figures_parts.png`, and how large. -1 if as none.
    #[func]
    fn stage_portrait(&self) -> Vector2 {
        self.stage.as_ref().and_then(|s| s.live.portrait).map_or(Vector2::new(-1.0, 1.0), |(k, l)| Vector2::new(k, l))
    }

    #[func]
    fn stage_choose(&mut self, what: i64, id: i64) {
        self.stage.iter_mut().for_each(|s| s.live.chosen = kind(what).map(|k| (k, id)));
    }

    /// How many of the marks of the outbreak are seen by now; those of a tick come late in it.
    #[func]
    fn stage_marks_known(&self) -> i64 {
        self.stage.as_ref().map_or(0, |s| s.live.shown_marks() as i64)
    }

    /// The buildings of a type, by number, the one with most others around it first.
    #[func]
    fn stage_buildings(&self, of: i64) -> PackedInt32Array {
        let Some(s) = &self.stage else { return PackedInt32Array::new() };
        let mut all: Vec<(u8, i32)> = (s.map.houses.iter().enumerate())
            .filter(|(_, h)| i64::from(h.kind) == of)
            .map(|(k, h)| (s.land.dense(h.x, h.y), k as i32))
            .collect();
        all.sort_by_key(|x| (std::cmp::Reverse(x.0), x.1));
        all.into_iter().map(|x| x.1).collect()
    }

    /// The buildings where the living and the undead are under one roof, most of them first; then those
    /// with undead at the doors.
    #[func]
    fn stage_beset(&self) -> PackedInt32Array {
        let Some(now) = self.stage.as_ref().and_then(|s| s.live.now()) else { return PackedInt32Array::new() };
        let all = now.houses.as_chunks::<4>().0.iter().enumerate().filter(|(_, h)| h[1] > 0 && (h[2] > 0 || h[3] > 0));
        let mut all: Vec<(u8, u8, i32)> = all.map(|(b, h)| (h[1].min(h[2]), h[3], b as i32)).collect();
        all.sort_by_key(|x| std::cmp::Reverse(*x));
        all.into_iter().map(|x| x.2).collect()
    }

    /// The fight of the newest tick with the most blows: where (x, z), how many, and how many are in it.
    #[func]
    fn stage_fight(&self) -> Vector4 {
        let now = self.stage.as_ref().and_then(|s| s.live.now());
        let most = now.and_then(|n| n.clashes.iter().filter(|c| !c.people.is_empty()).max_by_key(|c| c.blows.len()));
        most.map_or(Vector4::ZERO, |c| {
            let p = &c.people[0];
            Vector4::new(p.x, -p.y, c.blows.len() as f32, (c.people.len() + c.undead.len()) as f32)
        })
    }

    /// Where most of the undead are together out of doors: the middle of them (x, z), and how many within 20 m of it.
    #[func]
    fn stage_crowd(&self) -> Vector3 {
        let most = self.stage.as_ref().and_then(|s| s.live.crowd());
        most.map_or(Vector3::ZERO, |((x, y), n)| Vector3::new(x, -y, n as f32))
    }

    /// Whether fights are played, from the next tick on.
    #[func]
    fn stage_play_fights(&mut self, on: bool) {
        self.stage.iter_mut().for_each(|s| s.live.unseen = !on);
    }

    /// How many street lamps are known.
    #[func]
    fn stage_lamps(&self) -> i64 {
        self.stage.as_ref().map_or(0, |s| s.live.lamps.values().map(|v| v.len() as i64).sum())
    }
}

/// A newer snapshot for the stage too.
pub fn follow(stage: &mut Option<Stage>, s: Option<&Arc<sim_host::Snap>>) {
    if let (Some(stage), Some(s)) = (stage, s) {
        // (a scene is not to be interrupted: when it is over the newest is shown)
        if stage.play.is_none() {
            stage.live.take(s.clone());
        }
    }
}

/// People's portraits, made on a thread.
#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct Portraits {
    faces: Faces,
}

#[godot_api]
impl Portraits {
    /// Asks for the portrait of `id`, `cells` by `cells`, to be given back under `key`: one for all that is said here. `how`: 0 alive, 1 dead, 2 up again, and from 3 on as a
    /// brute, howler, lurker or runner; 7 wounded, 8 ill.
    #[func]
    #[allow(clippy::too_many_arguments)]
    fn want(
        &mut self,
        key: GString,
        id: i64,
        how: i64,
        cells: i64,
        body: i64,
        age: i64,
        skin: Color,
        hair: Color,
        top: Color,
    ) {
        let c = |c: Color| [c.r, c.g, c.b];
        let how = HOWS[how.clamp(0, HOWS.len() as i64 - 1) as usize];
        let who = face::Who {
            id: id as u32,
            age: age as i16,
            body: body as u8,
            skin: c(skin),
            hair: c(hair),
            top: c(top),
            how,
        };
        self.faces.want(key.to_string(), who, cells.clamp(4, 64) as usize);
    }

    /// The heads they are made of from here on, as red green blue alpha; of none, as they were before Phase 5.
    #[func]
    fn heads(&mut self, all: PackedByteArray) {
        self.faces.heads(all.to_vec());
    }

    /// Those made since: `[[key, cells, red green blue...], ...]`.
    #[func]
    fn made(&self) -> Array<VarArray> {
        let all = self.faces.made().into_iter();
        all.map(|(key, n, rgb)| varray![&GString::from(&key), n as i64, &PackedByteArray::from(rgb.as_slice())])
            .collect()
    }
}
