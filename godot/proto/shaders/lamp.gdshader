shader_type canvas_item;
render_mode unshaded, blend_add;
// A pool of light, seen from above.
void fragment() {
	float d = length(UV - 0.5) * 2.0;
	float f = clamp(1.0 - d, 0.0, 1.0);
	COLOR = vec4(COLOR.rgb * f * f * (1.6 - 0.6 * f) , 1.0);
}
