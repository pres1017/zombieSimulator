shader_type spatial;
render_mode unshaded, cull_back;
// Buildings, streets, vehicles, furniture: whatever is made of faces (rust proto/mesh.rs).
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/grille.gdshaderinc"
#include "res://proto/shaders/peep.gdshaderinc"

uniform sampler2DArray surfaces : filter_nearest_mipmap, repeat_enable;
uniform sampler2DArray openings : filter_nearest_mipmap, repeat_disable;
uniform sampler2DArray glass : filter_nearest_mipmap, repeat_disable;
// four bytes a building: how it is, how much of it is lit, how badly hurt, left alone
uniform sampler2D states : filter_nearest, repeat_disable;
uniform float blink = 0.0;
uniform bool vehicles = false;
// the building whose roof is off: which, how high its walls are left (m), how far it is open (0 to 1)
uniform vec3 opened = vec3(-1.0, 0.0, 0.0);
// this is what is in it
uniform bool rooms = false;

varying flat vec4 what;
varying flat vec4 paint;
varying flat vec4 state;
varying vec3 at;
varying vec3 facing;

void vertex() {
	what = CUSTOM0;
	paint = INSTANCE_CUSTOM;
	at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	facing = normalize(mat3(MODEL_MATRIX) * NORMAL);
	state = vec4(1.0 / 255.0, 0.0, 0.0, 0.0);
	if (what.z >= 0.0) {
		int id = int(what.z + 0.5);
		state = texelFetch(states, ivec2(id % 256, id / 256), 0);
	}
}

void fragment() {
	if (vehicles && COLOR.a < grille(FRAGCOORD.xy)) {
		discard;
	}
	bool own = abs(what.z - opened.x) < 0.5 && what.z >= 0.0;
	if (own && at.y > opened.y && 1.0 - opened.z < grille(FRAGCOORD.xy)) {
		discard;
	}
	if (rooms && opened.z < grille(FRAGCOORD.xy)) {
		discard;
	}
	if (!vehicles && !rooms && !own && unveiled(at) < grille(FRAGCOORD.xy)) {
		discard;
	}
	int mode = int(what.w + 0.5);
	vec3 base = texture(surfaces, vec3(UV * 0.25, what.x)).rgb;
	vec3 c = base * COLOR.rgb;
	vec3 shine = vec3(0.0);
	int bits = int(state.r * 255.0 + 0.5);
	bool power = (bits & 5) != 0 && (bits & 16) == 0; // (and nobody there hides)
	if (mode == 5) {
		c = base * COLOR.rgb * paint.rgb;
	}
	if (mode >= 1 && mode <= 3) {
		vec2 cell = mode == 3 ? vec2(floor(UV2.x), 0.0) : (mode == 1 ? floor(UV2) : vec2(0.0));
		vec2 in_it = UV2 - cell;
		vec2 uv = vec2(in_it.x, 1.0 - in_it.y);
		vec2 dx = vec2(dFdx(UV2.x), -dFdx(UV2.y));
		vec2 dy = vec2(dFdy(UV2.x), -dFdy(UV2.y));
		vec2 one = cell + floor(facing.xz * 3.0 + 0.5) * 17.0 + vec2(what.z * 0.37, what.z * 0.11);
		float lot = hash(one);
		if (mode != 1 || lot > 0.12) {
			vec4 o = textureGrad(openings, vec3(uv, what.y), dx, dy);
			float pane = textureGrad(glass, vec3(uv, what.y), dx, dy).r;
			if (mode == 3 && o.a < 0.5) {
				discard;
			}
			vec3 there = o.rgb / max(o.a, 0.01);
			if (mode == 3 && what.y > 23.5) {
				there *= COLOR.rgb;
			}
			// by day the sky is in the panes, by night the dark
			there = mix(there, there * mix(1.0, 0.55, night), pane);
			bool sign_ = what.y > 17.5 && what.y < 21.5; // painted to be read from the road, and lit
			if (sign_) {
				there *= 1.3;
			}
			c = mix(c, there, o.a);
			if (what.y > 21.5 && what.y < 22.5) {
				shine = power ? o.rgb * pane * (0.35 + 0.75 * night) : vec3(0.0); // the green cross
			} else if (sign_) {
				shine = power ? o.rgb * vec3(0.92, 0.80, 0.62) * smoothstep(0.05, 0.6, night) * 0.85 : vec3(0.0);
			} else if (pane > 0.4) {
				float who = hash(one + 7.3);
				if (who < state.g) {
					vec3 warm = mix(vec3(1.0, 0.70, 0.32), vec3(1.0, 0.86, 0.60), hash(one + 3.1));
					// brighter towards the lamp inside, with what stands on the sill dark before it
					float how = 0.72 + 0.28 * in_it.y;
					vec3 inside = mix(warm * how, there * warm * 1.9, 0.38);
					shine = inside * pane * smoothstep(0.02, 0.5, night) * 1.05;
				}
			}
			if (mode == 1 && o.a > 0.3 || what.y > 3.5 && what.y < 5.5) {
				float fate = hash(one + 11.7);
				if (state.b > 0.0 && fate < state.b) {
					vec4 b = textureGrad(openings, vec3(uv, 17.0), dx, dy);
					c = mix(c, b.rgb, step(0.5, b.a));
					shine *= 1.0 - step(0.5, b.a) * 0.8;
				}
				if (state.a > 0.08 + 0.84 * hash(one + 23.1)) { // (one after another, as the work goes on)
					vec4 b = textureGrad(openings, vec3(uv, 16.0), dx, dy);
					c = mix(c, b.rgb, step(0.5, b.a));
					shine *= 1.0 - step(0.5, b.a);
				}
			}
		}
		// walls gather dirt and shade at their foot
		c *= 0.80 + 0.20 * smoothstep(0.0, 0.7, at.y);
	}
	vec3 done = in_air(c, at, facing);
	if (mode == 4) {
		float on = vehicles ? mod(paint.a, 2.0) : (what.y > 0.5 ? float(bits & 1) : (power ? 1.0 : 0.0)); // (a street lamp is on the grid)
		done += COLOR.rgb * on * smoothstep(0.03, 0.4, night) * 1.1;
	} else if (mode == 6) {
		bool red = COLOR.r > COLOR.b;
		float on = vehicles ? mod(paint.a, 2.0) * step(0.5, red ? blink : 1.0 - blink) : 0.0;
		done = mix(done, COLOR.rgb * 1.15, on);
	}
	ALBEDO = out_of_screen(max(done, shine));
}
