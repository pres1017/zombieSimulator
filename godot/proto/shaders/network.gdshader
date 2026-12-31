shader_type spatial;
render_mode unshaded, cull_disabled;
// All roads from far away, each at least as wide as can be seen.
#include "res://proto/shaders/air.gdshaderinc"
uniform float pixel = 1.0; // m
varying flat float kind;
varying vec3 at;

void vertex() {
	kind = UV2.y;
	float least = pixel * (kind < 0.5 ? 1.6 : (kind < 1.5 ? 1.0 : 0.5));
	VERTEX += NORMAL * max(UV2.x, least);
	VERTEX.y *= max(1.0, pixel * 0.4);
	at = VERTEX;
}

void fragment() {
	// the small ones come in as one comes nearer
	float show = kind < 1.5 ? 1.0 : (kind < 2.5 ? smoothstep(110.0, 30.0, pixel) * 0.8 + 0.2 : smoothstep(34.0, 8.0, pixel));
	vec2 px = floor(FRAGCOORD.xy);
	if (show < fract(dot(px, vec2(0.5, 0.25)) + 0.12)) {
		discard;
	}
	vec3 c = kind < 0.5 ? vec3(0.66, 0.60, 0.54) : (kind < 1.5 ? vec3(0.58, 0.55, 0.52) : (kind < 2.5 ? vec3(0.62, 0.57, 0.46) : vec3(0.46, 0.45, 0.46)));
	ALBEDO = out_of_screen(in_air(c, vec3(at.x, 0.0, at.z), vec3(0.0, 1.0, 0.0)));
	vec3 ink = kind < 0.5 ? vec3(0.74, 0.76, 0.62) : (kind < 1.5 ? vec3(0.50, 0.57, 0.46) : (kind < 2.5 ? vec3(0.27, 0.35, 0.29) : vec3(0.40, 0.42, 0.40)));
	ALBEDO = mix(ALBEDO, ink, chart);
}
