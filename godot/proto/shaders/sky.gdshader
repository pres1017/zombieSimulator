shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never;
// What is over the roofs when the camera looks along a street: the haze, and above it low cloud.
#include "res://proto/shaders/air.gdshaderinc"
varying vec3 at;

void vertex() {
	at = VERTEX;
}

void fragment() {
	float up = at.y / 130.0;
	float turn = atan(at.x, at.z) * 9.0;
	float c = cloud(vec2(turn, up * 7.0)) * 0.6 + cloud(vec2(turn * 2.7, up * 19.0) + 5.0) * 0.4;
	vec3 high = mix(haze.rgb * 0.62, haze.rgb * 1.10, c);
	ALBEDO = clamp(mix(haze.rgb, high, smoothstep(0.02, 0.42, up)), 0.0, 1.0);
}
