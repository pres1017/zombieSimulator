shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never, shadows_disabled;
// The dark where something stands on the ground, by day and by night: bands along walls (their corners say
// how dark), and a soft round under each vehicle and each pair of feet. Only in the refined treatment.
uniform bool rounds = false;
varying vec2 on;

void vertex() {
	on = UV * 2.0 - 1.0;
	if (rounds) {
		vec3 p = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
		p.y += 0.084;
		VERTEX = (inverse(MODEL_MATRIX) * vec4(p, 1.0)).xyz;
	}
}

void fragment() {
	float there = COLOR.a;
	if (rounds) {
		float far = mix(length(on), pow(dot(on * on, on * on), 0.25), COLOR.r); // (a car is no circle)
		there *= 1.0 - smoothstep(mix(0.15, 0.62, COLOR.r), 1.0, far);
	} else {
		there *= there * 2.0;
	}
	ALBEDO = vec3(0.030, 0.030, 0.040);
	ALPHA = there;
}
