shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never;
// The shadow of a flat picture: the picture turned across the sun and laid on the ground.
stencil_mode read, write, compare_not_equal, 1;
uniform vec2 fall = vec2(0.5, 0.3);
uniform vec4 shade : source_color = vec4(0.03, 0.04, 0.09, 0.42);
uniform float rows = 5.0; // of plants in the picture
uniform sampler2D pic : filter_nearest_mipmap, repeat_disable;
uniform bool figures = false;
uniform float larger = 1.0;

void vertex() {
	vec3 foot = MODEL_MATRIX[3].xyz;
	float size = length(MODEL_MATRIX[0].xyz);
	vec2 side = normalize(vec2(-fall.y, fall.x) + 1e-5);
	vec2 q = vec2(VERTEX.x, VERTEX.y + 0.5);
	if (figures) {
		float k = INSTANCE_CUSTOM.x;
		q = vec2(q.x * 1.6, max(q.y * 2.1333 - 0.4666, 0.0)) * larger;
		UV = (vec2(mod(k, 32.0), floor(k / 32.0)) + vec2(UV.x, UV.y * 0.78)) / vec2(32.0, 80.0);
		if (k < 0.0 || fract(INSTANCE_CUSTOM.w * 0.5) > 0.3) {
			size = 0.0;
		}
	} else {
		float k = INSTANCE_CUSTOM.x;
		UV = (vec2(mod(k, 4.0), floor(k / 4.0)) + UV) / vec2(4.0, rows);
	}
	vec3 p = foot;
	// (indoors a small one, on the floor they stand on)
	bool inside = figures && foot.y > 0.05;
	p.xz += side * q.x * size + fall * q.y * size * (inside ? 0.25 : 1.0);
	p.y = inside ? foot.y + 0.03 : 0.095;
	VERTEX = (VIEW_MATRIX * vec4(p, 1.0)).xyz;
	POSITION = PROJECTION_MATRIX * vec4(VERTEX, 1.0);
}

void fragment() {
	if (texture(pic, UV).a < 0.5) {
		discard;
	}
	ALBEDO = shade.rgb;
	ALPHA = shade.a;
}
