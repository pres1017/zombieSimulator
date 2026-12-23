use godot::prelude::*;
struct Zsim;
#[gdextension]
unsafe impl ExtensionLibrary for Zsim {}

#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct SimHost {}
#[godot_api]
impl SimHost {
    #[func]
    fn engine_rev(&self) -> i64 { sim_host::ENGINE_REV as i64 }
}
