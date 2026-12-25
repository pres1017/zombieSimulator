shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never, shadows_disabled;
// Smoke and flames: each instance is one puff that rises, thins and begins again. Which it is, where
// in its life it began, how strong and how large come with it.
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/sprite.gdshaderinc"
uniform float time = 0.0;
uniform float pixel = 1.0;
varying flat vec4 it;
varying flat float age;
varying flat vec3 foot;
varying vec2 in_it;

void vertex() {
	it = INSTANCE_CUSTOM;
	foot = MODEL_MATRIX[3].xyz;
	bool flame = it.x == 1.0;
	float lives = flame ? 0.9 : (it.x == 0.0 ? 9.0 : 11.0);
	float t = time / lives + it.y;
	age = fract(t);
	float k = floor(t) + it.y * 57.0;
	in_it = UV - 0.5;
	float size = it.w;
	vec3 p = foot;
	if (flame) {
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
	p.y += (VERTEX.y + 0.4) * size * stretch;
	VERTEX = (VIEW_MATRIX * vec4(p, 1.0)).xyz;
	POSITION = PROJECTION_MATRIX * vec4(VERTEX, 1.0);
}

void fragment() {
	// in squares, as everything here
	vec2 q = (floor(in_it * 14.0) + 0.5) / 14.0;
	float k = it.y * 31.0;
	if (it.x == 1.0) {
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
		ALBEDO = out_of_screen(c * (ambient + sun_color * 0.75) * 1.05 + glow);
		ALPHA = it.z * smoothstep(0.0, 0.10, age) * (1.0 - age) * (it.x == 0.0 ? 0.85 : 0.80);
	}
}
