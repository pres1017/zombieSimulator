// The light everything in the prototype stands in. It is worked out here and not by Godot, so that
// a hundred lamps cost what one does: they are drawn from above into one small picture (`lamps`)
// that every surface looks up. Colors are as on the screen throughout.
uniform vec3 sun_dir = vec3(0.4, 0.8, 0.3);
uniform vec3 sun_color = vec3(0.9, 0.85, 0.75);
uniform vec3 ambient = vec3(0.45, 0.48, 0.55);
uniform float night = 0.0;
// the refined treatment of the close-range experiment (docs/phase-3f-close-look.md): 0 or 1
uniform float refined = 0.0;
// more of it on the map than on the street, or a county at night is nothing but black
uniform float lift = 1.0;
uniform sampler2D lamps : filter_linear, repeat_disable;
// where the picture lies: the northwest corner, m, and one over its size
uniform vec4 lamps_rect = vec4(0.0, 0.0, 1.0, 1.0);

vec3 lamp_light(vec3 at, vec3 n) {
	vec2 uv = (at.xz + n.xz * 1.6 - lamps_rect.xy) * lamps_rect.zw;
	return texture(lamps, uv).rgb * clamp(1.15 - at.y * 0.10, 0.16, 1.0);
}

vec3 in_air(vec3 c, vec3 at, vec3 n) {
	float s = max(dot(n, sun_dir), 0.0);
	vec3 sky = ambient * (0.80 + 0.20 * n.y);
	return c * ((sky + sun_color * s) * lift + lamp_light(at, n) * 1.35);
}

// (the picture is shown as it is written: nothing converts it on the way)
vec3 out_of_screen(vec3 c) {
	return clamp(c, 0.0, 1.0);
}

float hash(vec2 p) {
	vec3 q = fract(vec3(p.xyx) * 0.1031);
	q += dot(q, q.yzx + 33.33);
	return fract((q.x + q.y) * q.z);
}

// Broad and without edges, 0 to 1.
float cloud(vec2 p) {
	vec2 i = floor(p);
	vec2 f = fract(p);
	f = f * f * (3.0 - 2.0 * f);
	return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + 1.0), f.x), f.y);
}
