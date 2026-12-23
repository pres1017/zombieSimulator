// Stretches of road: a unit square each, made as long and as wide as the road is, and never
// thinner than can be seen.
shader_type canvas_item;

#include "light.gdshaderinc"

uniform float ppm = 0.05;
varying vec2 at; // m from the middle of the stretch
varying flat vec3 way; // half its length, half its width as drawn, kind

void vertex() {
	float kind = INSTANCE_CUSTOM.z;
	float least = kind < 0.5 ? 1.3 : kind < 1.5 ? 0.9 : 0.45; // pixels, half
	float wide = max(INSTANCE_CUSTOM.y, least / ppm);
	way = vec3(INSTANCE_CUSTOM.x, wide, kind);
	at = VERTEX * 2.0 * vec2(INSTANCE_CUSTOM.x + wide, wide);
	VERTEX = at;
}

void fragment() {
	// round ends, so that stretches meet without gaps
	float d = length(vec2(max(abs(at.x) - way.x, 0.0), at.y)) - way.y;
	vec3 c = way.z < 0.5 ? vec3(0.80, 0.70, 0.48) : way.z < 1.5 ? vec3(0.74, 0.68, 0.54)
			: way.z < 3.5 ? vec3(0.60, 0.585, 0.53) : vec3(0.50, 0.45, 0.35);
	// from afar the small roads give way to the large
	float far = way.z < 1.5 ? 1.0 : mix(0.16, 1.0, smoothstep(0.015, 0.12, ppm));
	COLOR = vec4(daylight(c, 0.0), far * smoothstep(0.5, -0.5, d * ppm));
}
