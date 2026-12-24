shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never, shadows_disabled;
// The same faces once more, laid flat on the ground away from the sun. The stencil lets the
// ground be darkened once, however many faces lie over each other.
stencil_mode read, write, compare_not_equal, 1;
uniform vec2 fall = vec2(0.5, 0.3);
uniform vec4 shade : source_color = vec4(0.03, 0.04, 0.09, 0.42);

void vertex() {
	vec3 p = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	p.xz += fall * max(p.y, 0.0);
	p.y = 0.095;
	VERTEX = (inverse(MODEL_MATRIX) * vec4(p, 1.0)).xyz;
}

void fragment() {
	ALBEDO = shade.rgb;
	ALPHA = shade.a;
}
