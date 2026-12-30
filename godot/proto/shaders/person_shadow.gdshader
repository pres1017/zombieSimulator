shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never;
// Their shadow: the body itself, laid on the ground along the light.
stencil_mode read, write, compare_not_equal, 1;
#include "res://proto/shaders/person.gdshaderinc"
uniform vec2 fall = vec2(0.5, 0.3);
uniform vec4 shade : source_color = vec4(0.03, 0.04, 0.09, 0.42);

void vertex() {
	vec3 v = VERTEX;
	vec3 n = NORMAL;
	stand(MODEL_MATRIX, CUSTOM0, INSTANCE_CUSTOM, 1.0, v, n);
	float floor_ = MODEL_MATRIX[3].y;
	bool inside = floor_ > 0.05;
	v.xz += fall * (v.y - floor_) * (inside ? 0.25 : 1.0);
	v.y = inside ? floor_ + 0.03 : 0.095;
	if (fract(INSTANCE_CUSTOM.w * 0.5) > 0.3) {
		v = vec3(0.0, -50.0, 0.0);
	}
	VERTEX = (inverse(MODEL_MATRIX) * vec4(v, 1.0)).xyz;
	POSITION = PROJECTION_MATRIX * VIEW_MATRIX * vec4(v, 1.0);
}

void fragment() {
	ALBEDO = shade.rgb;
	ALPHA = shade.a;
}
