shader_type spatial;
render_mode unshaded, cull_back;
// Buildings, streets, vehicles, furniture: whatever is made of faces (rust proto/mesh.rs).
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/grille.gdshaderinc"
#include "res://proto/shaders/peep.gdshaderinc"

uniform sampler2DArray surfaces : filter_nearest_mipmap, repeat_enable;
uniform sampler2DArray openings : filter_nearest_mipmap, repeat_disable;
uniform sampler2DArray glass : filter_nearest_mipmap, repeat_disable;
// four bytes a building: how it is (32 was besieged, 64 given up, 128 burnt), how much of it is lit, how
// badly hurt, how far boarded up
uniform sampler2D states : filter_nearest, repeat_disable;
uniform float blink = 0.0;
uniform bool vehicles = false;
uniform float time = 0.0;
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

// Where dirty hands were laid on a wall and slid down it, 0 to 1. on: along it and up it, m.
float hands(vec2 on, float wall) {
	float much = 0.0;
	for (float k = 0.0; k < 2.0; k++) {
		vec2 g = on * vec2(0.95, 1.10) + k * vec2(0.43, 0.57);
		vec2 one = floor(g) + wall + k * 31.0;
		if (hash(one) > 0.42) {
			continue;
		}
		vec2 f = (fract(g) - vec2(0.3 + 0.4 * hash(one + 5.1), 0.62)) / vec2(0.95, 1.10);
		f.x += f.y * (hash(one + 2.7) - 0.5) * 0.7;
		float palm = 1.0 - smoothstep(0.75, 1.15, length(f / vec2(0.105, 0.10)));
		float finger = step(abs(fract(f.x / 0.056) - 0.5), 0.33) * step(abs(f.x), 0.112) * step(0.0, f.y)
				* step(f.y, 0.24 - 6.0 * f.x * f.x);
		float slid = step(abs(f.x), 0.10) * step(f.y, 0.0) * max(1.0 + f.y / (0.22 + 0.4 * hash(one + 8.3)), 0.0)
				* (0.35 + 0.65 * hash(vec2(floor(f.x * 38.0), one.x)));
		much = max(much, max(palm, max(finger * 0.9, slid * 0.8)));
	}
	return much;
}

// What years of weather do to a surface: nothing out there is of one color from end to end.
vec3 worn(vec3 c, int kind, vec2 on) {
	float broad = 0.55 * cloud(on * 0.23 + what.z * 3.7) + 0.45 * cloud(on * 0.9 + what.z * 1.3);
	float close = texture(surfaces, vec3(on.yx * 0.085 + what.z * 0.11, 2.0)).g;
	float v = (broad - 0.5) * 0.42 + (close - 0.80) * 0.7;
	c *= 1.0 + 0.68 * v;
	if (kind == 6 || kind == 7 || kind == 3) {
		// roofs: patches that were mended, rust, and moss where it stays wet
		vec2 patch_ = floor(on * vec2(0.42, 0.55) + what.z * 0.7);
		c *= hash(patch_ + 3.7) > 0.93 ? 0.86 : 1.0;
		vec3 other = kind == 6 ? vec3(0.27, 0.29, 0.19) : vec3(0.40, 0.27, 0.19);
		c = mix(c, other, smoothstep(0.02, 0.20, v) * (kind == 6 ? 0.26 : 0.34));
	} else if (kind == 11 || kind == 12) {
		// what is paved: oil, tar in the cracks, and dust at its edges
		c = mix(c, vec3(dot(c, vec3(0.333))) * vec3(1.05, 1.0, 0.92), 0.4);
		c *= 1.0 - 0.15 * smoothstep(0.62, 0.84, cloud(on * 0.55 + 9.0) + (close - 0.80) * 1.1);
	} else if (abs(facing.y) < 0.5) {
		// walls: rain runs down them, and they bleach from above
		float run = texture(surfaces, vec3(on.x * 0.23 + what.z, 0.37 + on.y * 0.012, 2.0)).g;
		c *= 1.0 - 0.22 * smoothstep(0.80, 0.70, run) * smoothstep(0.2, 2.2, at.y);
		c = mix(c, c * vec3(0.78, 0.74, 0.66), smoothstep(0.95, 0.0, at.y) * 0.75);
		c = mix(c, vec3(dot(c, vec3(0.333))), 0.12);
	}
	return c;
}

// What is paved after rain: darker, with the sky and the lamps in it, drawn out towards the eye. The lamps are
// looked up where they would be seen in it.
vec3 soaked(vec3 c) {
	vec3 to = normalize(at - eye);
	float broad = cloud(at.xz * 0.21) * 0.6 + cloud(at.xz * 0.83 + 7.0) * 0.4;
	float close = texture(surfaces, vec3(at.xz * 0.21, 11.0)).g - 0.8;
	float pool = smoothstep(0.50, 0.66, broad - close * 0.5);
	float glance = 1.0 - abs(to.y);
	float how = wet * (0.30 + 0.70 * pool) * (0.18 + 0.82 * glance * glance);
	vec2 off = to.xz / max(-to.y, 0.05) + (vec2(cloud(at.xz * 2.3), cloud(at.zx * 2.3 + 3.0)) - 0.5) * 0.30 * (1.0 - 0.7 * pool);
	vec3 seen = vec3(0.0);
	for (int k = 0; k < 4; k++) {
		float high = 3.2 + 2.3 * float(k);
		vec3 l = texture(lamps, (at.xz + off * high - lamps_rect.xy) * lamps_rect.zw).rgb;
		seen += l * l * (1.0 - 0.18 * float(k));
	}
	return c * (1.0 - 0.42 * wet) + how * (haze.rgb * 0.42 + seen * 0.85);
}

// What is behind a shop's window: a room as wide as the shop, its shelves in rows, tubes along its ceiling. There
// is none: it is looked up along the line of sight. lit: whether the tubes are on; hurt: how much was taken.
vec3 shop_inside(vec3 to, float lit, float hurt) {
	vec2 side = vec2(facing.z, -facing.x);
	float u = dot(at.xz, side);
	vec3 d = vec3(dot(to.xz, side), to.y, max(-dot(to, facing), 0.02)); // along the front, up, inwards
	const float DEEP = 6.5;
	const float HIGH = 3.15;
	const float APART = 2.7;
	float t = DEEP / d.z;
	int hit = 0;
	float level = d.y < 0.0 ? 0.05 : HIGH;
	float tv = (level - at.y) / (abs(d.y) < 1e-4 ? -1e-4 : d.y);
	if (tv > 0.0 && tv < t) {
		t = tv;
		hit = d.y < 0.0 ? 1 : 2;
	}
	float first = d.x > 0.0 ? ceil(u / APART) : floor(u / APART);
	for (float k = 0.0; k < 3.0; k++) {
		float ts = ((first + sign(d.x) * k) * APART - u) / (abs(d.x) < 1e-4 ? 1e-4 : d.x);
		float in_ = ts * d.z;
		if (ts > 0.0 && ts < t && in_ > 1.3 && in_ < 5.2 && at.y + d.y * ts < 1.75) {
			t = ts;
			hit = 3;
			break;
		}
	}
	vec3 p = vec3(u, at.y, 0.0) + d * t;
	vec3 c;
	if (hit == 1) {
		c = texture(surfaces, vec3(p.xz * 0.25, 20.0)).rgb * vec3(0.60, 0.62, 0.56);
		c *= 0.55 + 0.45 * smoothstep(0.0, 0.7, abs(fract(p.x / APART + 0.5) - 0.5) * APART);
	} else if (hit == 2) {
		c = vec3(0.50, 0.52, 0.48);
		float tube = step(abs(fract(p.x / APART) - 0.5), 0.05) * step(fract(p.z * 0.5), 0.8);
		c = mix(c, vec3(2.2), tube * lit);
	} else {
		vec2 on = hit == 3 ? p.zy : p.xy;
		c = texture(surfaces, vec3(on.x * 0.25, -on.y * 0.25, 27.0)).rgb;
		c = mix(c, vec3(dot(c, vec3(0.333))), 0.45) * 0.95;
		// (what was carried off left its place empty)
		c = mix(c, vec3(0.13, 0.14, 0.13), step(hash(floor(vec2(on.x * 2.2, on.y * 1.9)) + what.z), hurt * 0.95));
		if (hit == 0 && p.y > 2.1) {
			c = vec3(0.52, 0.55, 0.50);
		}
	}
	float far_ = 1.0 - 0.45 * clamp(p.z / DEEP, 0.0, 1.0);
	vec3 by_day = (ambient + sun_color * 0.35) * mix(0.85, 0.16, clamp(p.z / 4.0, 0.0, 1.0));
	return c * (by_day + lit * vec3(0.74, 1.02, 0.86) * far_ * mix(0.55, 1.0, night));
}

void fragment() {
	if (vehicles && COLOR.a < grille(FRAGCOORD.xy)) {
		discard;
	}
	bool own = abs(what.z - opened.x) < 0.5 && what.z >= 0.0;
	if (own && at.y > opened.y && 1.0 - opened.z < grille(FRAGCOORD.xy)) {
		discard;
	}
	if (own && COLOR.a < 0.95 && opened.z > grille(FRAGCOORD.xy)) {
		discard; // (a wall that stands within the rectangle its rooms are laid out over)
	}
	if (rooms && opened.z < grille(FRAGCOORD.xy)) {
		discard;
	}
	if (!vehicles && !rooms && !own && unveiled(at, VIEW_MATRIX, PROJECTION_MATRIX[3][3] < 0.5) < grille(FRAGCOORD.xy)) {
		discard;
	}
	int mode = int(what.w + 0.5);
	vec3 base = texture(surfaces, vec3(UV * 0.25, what.x)).rgb;
	vec3 c = base * COLOR.rgb;
	vec3 shine = vec3(0.0);
	float opening = 0.0;
	int bits = int(state.r * 255.0 + 0.5);
	bool power = (bits & 5) != 0 && (bits & 16) == 0; // (and nobody there hides)
	if (mode == 5) {
		c = base * COLOR.rgb * paint.rgb;
		if (refined > 0.5) {
			// paint that has stood in the sun for years, with the road's dust along its foot
			vec3 dull = mix(paint.rgb, vec3(dot(paint.rgb, vec3(0.333))), 0.26) * 0.90;
			float spots = texture(surfaces, vec3(UV * 0.31 + paint.rg * 3.0, 9.0)).g;
			c = base * COLOR.rgb * dull * (0.90 + 0.22 * spots);
			c = mix(c, vec3(0.38, 0.33, 0.26), smoothstep(0.85, 0.25, at.y) * (0.28 + 0.3 * spots));
		}
	} else if (refined > 0.5 && !vehicles && !rooms) {
		c = worn(c, int(what.x + 0.5), abs(facing.y) > 0.5 ? at.xz : vec2(dot(at.xz, vec2(facing.z, -facing.x)), at.y));
	} else if (refined > 0.5 && rooms) {
		// a roof is over it: less of the sky comes in, and years of feet and hands are on it
		c = mix(c, vec3(dot(c, vec3(0.333))) * vec3(1.03, 1.0, 0.95), 0.20);
		c *= (0.80 + 0.16 * cloud(at.xz * 0.8)) * (abs(facing.y) < 0.5 ? 0.90 : 1.0);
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
			opening = o.a;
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
			} else if (pane > 0.4 && era > 0.5 && what.y > 3.5 && what.y < 5.5) {
				vec3 to = PROJECTION_MATRIX[3][3] < 0.5 ? normalize(at - eye) : -INV_VIEW_MATRIX[2].xyz;
				vec3 seen = shop_inside(to, power && state.g > 0.0 ? 1.0 : 0.0, state.b);
				// (the pane has the sky in it by day, and is never clean)
				seen += haze.rgb * 0.16 * (1.0 - night) + there * 0.10;
				shine = seen * (0.94 + 0.06 * cloud(at.xy * 3.0 + at.zz));
				c = vec3(0.0);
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
	if (!vehicles && bits >= 32 && abs(facing.y) < 0.9 && what.z >= 0.0) {
		// what was done to its walls: at the height of hands where the undead pressed on it
		vec2 on = vec2(dot(at.xz, vec2(facing.z, -facing.x)), at.y);
		float spots = texture(surfaces, vec3(on * vec2(0.055, 0.045) + what.z * 0.13, 9.0)).r;
		if ((bits & 32) != 0 && !rooms) {
			float reach = smoothstep(2.3, 1.0, at.y) * smoothstep(0.15, 0.7, at.y);
			c = mix(c, vec3(0.17, 0.135, 0.10) * (0.8 + 0.4 * spots), hands(on, what.z) * reach * 0.82);
			c = mix(c, c * vec3(0.62, 0.55, 0.48), smoothstep(0.55, 0.85, spots + reach * 0.22) * reach);
		}
		if ((bits & 64) != 0) {
			// nobody washes it any more
			float run = hash(vec2(floor(on.x * 5.0), what.z)) * smoothstep(0.0, 3.0, at.y);
			c = mix(c, vec3(dot(c, vec3(0.33))) * vec3(0.86, 0.88, 0.74), 0.30 + 0.25 * step(0.6, run));
			c = mix(c, vec3(0.20, 0.25, 0.13), smoothstep(1.3, 0.0, at.y) * step(0.5, hash(floor(on * 6.0))) * 0.55);
		}
	}
	if ((bits & 128) != 0 && what.z >= 0.0 && !rooms && !vehicles) {
		vec2 on = abs(facing.y) > 0.5 ? at.xz : vec2(dot(at.xz, vec2(facing.z, -facing.x)), at.y);
		float soot = texture(surfaces, vec3(on * 0.05 + what.z * 0.07, 9.0)).r;
		float high = abs(facing.y) > 0.3 ? 1.0 : smoothstep(0.0, 3.2, at.y);
		bool burns = state.a > 0.5;
		vec3 coal = texture(surfaces, vec3(on * 0.25, 23.0)).rgb * vec3(0.36, 0.33, 0.32);
		float gone = step((burns ? 0.62 : 0.50) - 0.42 * high, soot * 0.8);
		c = mix(c * 0.55, coal, gone);
		// the roof has fallen in, and what holds it up is seen
		float hole = abs(facing.y) > 0.3 ? step(burns ? 0.72 : 0.50, hash(floor(on * 0.55) + what.z)) : 0.0;
		if (hole > 0.5) {
			float beam = step(0.80, fract(on.x * 0.9 + what.z)) + step(0.88, fract(on.y * 0.45));
			c = mix(vec3(0.055, 0.045, 0.045), coal * 0.75, min(beam, 1.0));
		}
		shine = vec3(0.0);
		if (opening > 0.5) {
			hole = 1.0;
			c = mix(c, vec3(0.04, 0.035, 0.035), 0.8);
		}
		if (burns) {
			float licks = 0.55 + 0.45 * hash(floor(on * 1.7) + floor(time * 7.0));
			shine = vec3(1.0, 0.44, 0.13) * hole * licks * 0.9;
		}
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
	if (wet > 0.0 && !vehicles && !rooms && facing.y > 0.9 && (int(what.x + 0.5) == 11 || int(what.x + 0.5) == 12 || (int(what.x + 0.5) == 22 && at.y < 0.3))) {
		done = soaked(done);
	}
	// (a light in the haze carries farther than what it falls on)
	ALBEDO = through_air(max(done, shine), -VERTEX.z * (1.0 - 0.35 * step(0.25, dot(shine, vec3(0.333)))), at.y);
}
