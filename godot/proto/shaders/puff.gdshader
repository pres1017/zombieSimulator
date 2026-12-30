shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never, shadows_disabled;
// Smoke and flames: each instance is one puff that rises, thins and begins again. Which it is, where
// in its life it began, how strong and how large come with it. And what is over in a moment, which comes with
// its age: 3 the fire of a shot, 4 blood where something lands, 5 the round on its way, 6 the dust of one that
// went past.
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/sprite.gdshaderinc"
uniform float time = 0.0;
uniform float pixel = 1.0;
varying flat vec4 it;
varying flat float age;
varying flat vec3 foot;
varying vec2 in_it;

varying float ahead; // m before the eye
void vertex() {
	it = INSTANCE_CUSTOM;
	bool brief = it.x > 2.5;
	foot = MODEL_MATRIX[3].xyz;
	bool flame = it.x == 1.0;
	float lives = flame ? 0.9 : (it.x == 0.0 ? 9.0 : 11.0);
	float t = time / lives + it.y;
	age = brief ? it.y : fract(t);
	float k = floor(t) + it.y * 57.0;
	in_it = UV - 0.5;
	float size = it.w;
	vec3 p = foot;
	if (it.x > 6.5) {
		// (the glow about a lamp, and the light under it)
	} else if (brief) {
		bool drops = it.x == 4.0 || it.x == 6.0;
		size *= drops ? 0.55 + 0.45 * age : 1.0;
		p.y -= drops ? age * age * 0.55 : 0.0;
	} else if (flame) {
		size *= 0.55 + 0.45 * sin(age * 3.1416);
		p.y += age * it.w * 0.45;
		p.xz += (vec2(hash(vec2(k, 1.0)), hash(vec2(k, 2.0))) - 0.5) * 0.9;
	} else {
		float up = it.x == 0.0 ? 7.0 : 24.0;
		size *= 0.45 + age * 2.1;
		p.y += up * (1.0 - (1.0 - age) * (1.0 - age));
		// (the wind over the county, from the southwest)
		p.xz += vec2(0.8, -0.6) * up * age * age * 0.75 + (vec2(hash(vec2(k, 3.0)), hash(vec2(k, 4.0))) - 0.5) * size * 0.5;
	}
	p += vec3(across.x, 0.0, across.y) * VERTEX.x * size;
	p.y += it.x > 7.5 ? (VERTEX.y + 0.5) * size : (VERTEX.y + (brief ? 0.0 : 0.4)) * size * stretch;
	VERTEX = (VIEW_MATRIX * vec4(p, 1.0)).xyz;
	VERTEX.z += brief ? 1.4 : 0.0; // (before whoever it comes from)
	ahead = -VERTEX.z;
	POSITION = PROJECTION_MATRIX * vec4(VERTEX, 1.0);
}

void fragment() {
	// in squares, as everything here
	if (it.x > 6.5) {
		vec3 of = vec3(1.0, 0.62, 0.26);
		float how;
		if (it.x < 7.5) {
			float r = length(in_it) * 2.0;
			how = 0.42 * pow(max(1.0 - r, 0.0), 2.2) + 0.85 * smoothstep(0.17, 0.05, r);
			of = mix(of, vec3(1.0, 0.90, 0.66), smoothstep(0.20, 0.04, r));
		} else {
			float down = in_it.y + 0.5; // 0 at the lamp
			float wide = 0.05 + 0.40 * down;
			how = 0.17 * smoothstep(wide, wide * 0.35, abs(in_it.x)) * (1.0 - 0.75 * down);
		}
		// (dithered in few steps, as everything here)
		how = floor(how * 24.0 + hash(floor(FRAGCOORD.xy))) / 24.0;
		ALBEDO = of;
		ALPHA = clamp(how, 0.0, 1.0) * it.z;
	} else {
	vec2 q = (floor(in_it * 14.0) + 0.5) / 14.0;
	float k = it.y * 31.0;
	if (it.x == 5.0) {
		if (max(abs(in_it.x), abs(in_it.y)) > 0.35) {
			discard;
		}
		ALBEDO = vec3(1.0, 0.90, 0.62);
		ALPHA = 0.9;
	} else if (it.x == 3.0) {
		// a star with uneven points, gone in a tenth of a second
		vec2 f = (floor(in_it * 9.0) + 0.5) / 9.0;
		float turn = atan(f.y, f.x);
		float points = 0.24 + 0.20 * pow(abs(cos(turn * 2.5 + it.w * 40.0)), 3.0);
		float in_ = points * (1.0 - 0.55 * age) - length(f);
		if (in_ < 0.0) {
			discard;
		}
		ALBEDO = mix(vec3(1.0, 0.66, 0.24), vec3(1.0, 0.96, 0.80), step(0.10, in_));
		ALPHA = 1.0;
	} else if (it.x == 4.0 || it.x == 6.0) {
		// a few drops, thrown out and falling
		vec2 f = floor(in_it * 11.0);
		float far_ = length((f + 0.5) / 11.0);
		float drop = hash(f + vec2(floor(it.w * 100.0), 3.0));
		if (far_ > 0.20 + 0.30 * age || drop < 0.42 + 0.45 * age || far_ < 0.30 * age - 0.05) {
			discard;
		}
		vec3 of = it.x == 4.0 ? vec3(0.42, 0.045, 0.04) : vec3(0.52, 0.47, 0.40);
		ALBEDO = out_of_screen(of * (ambient + sun_color * 0.75) * (0.85 + 0.5 * drop) + (it.x == 4.0 ? vec3(0.03, 0.0, 0.0) : vec3(0.0)));
		ALPHA = 0.95;
	} else if (it.x == 1.0) {
		float tall = q.y + 0.5; // 0 at the tip
		float wave = 0.10 * sin(q.y * 11.0 + time * 13.0 + k);
		float wide = 0.40 * smoothstep(0.0, 0.75, tall) * (1.0 - 0.45 * smoothstep(0.8, 1.0, tall));
		float in_ = wide - abs(q.x + wave * (1.0 - tall)) - 0.10 * hash(vec2(floor(q.x * 14.0) + k, floor(q.y * 14.0 + time * 14.0)));
		if (in_ < 0.0) {
			discard;
		}
		vec3 c = mix(vec3(0.86, 0.25, 0.07), vec3(1.0, 0.62, 0.16), step(0.09, in_));
		ALBEDO = mix(c, vec3(1.0, 0.92, 0.56), step(0.19, in_));
		ALPHA = 0.92;
	} else {
		float r = length(q) + 0.16 * hash(vec2(floor(q.x * 7.0) + k, floor(q.y * 7.0)));
		if (r > 0.48) {
			discard;
		}
		float lit = 0.80 - 0.42 * (q.y + q.x * 0.5);
		vec3 c = (it.x == 0.0 ? vec3(0.82, 0.82, 0.84) : mix(vec3(0.17, 0.155, 0.16), vec3(0.42, 0.40, 0.41), age)) * lit;
		vec3 glow = it.x == 2.0 && it.z > 0.6 ? vec3(0.85, 0.32, 0.10) * (1.0 - smoothstep(0.0, 0.28, age)) * 0.8 : vec3(0.0);
		ALBEDO = through_air(c * (ambient + sun_color * 0.75) * 1.05 + glow, ahead, 3.0);
		ALPHA = it.z * smoothstep(0.0, 0.10, age) * (1.0 - age) * (it.x == 0.0 ? 0.85 : 0.80);
	}
}
}
