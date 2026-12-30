shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never, shadows_disabled;
// What lies flat on the ground: blood, glass, torn-up earth (rust proto/scars.rs).
#include "res://proto/shaders/air.gdshaderinc"
uniform sampler2DArray marks : filter_nearest_mipmap, repeat_disable;
varying flat vec4 what;
varying vec3 at;

void vertex() {
	what = INSTANCE_CUSTOM;
	// (above the paint of the road, under the shadows)
	at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	at.y += 0.086;
	VERTEX = (inverse(MODEL_MATRIX) * vec4(at, 1.0)).xyz;
}

void fragment() {
	vec4 m = texture(marks, vec3(UV, what.x));
	float there = m.a * COLOR.a;
	if (there < 0.03) {
		discard;
	}
	vec3 c = m.rgb * COLOR.rgb;
	if (era > 0.5 && c.r > c.g * 1.8) { // (blood dries dark)
		c = mix(vec3(c.r * 0.45), c, 0.72) * 0.62;
	}
	vec3 up = vec3(0.0, 1.0, 0.0);
	vec3 l = in_air(c, vec3(at.x, 0.1, at.z), up);
	// what is still wet has the sky in it, and by night the nearest lamp
	float damp = what.y * step(1.05, m.r * 1.12) * 0.5;
	l += damp * (ambient * 0.35 + sun_color * 0.25 + lamp_light(vec3(at.x, 0.1, at.z), up) * 0.5);
	ALBEDO = through_air(l, -VERTEX.z, 0.0);
	ALPHA = there;
}
