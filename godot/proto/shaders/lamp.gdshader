shader_type canvas_item;
render_mode unshaded, blend_add;
// A pool of light, seen from above.
void fragment() {
	float d = length(UV - 0.5) * 2.0;
	float f = clamp(1.0 - d, 0.0, 1.0);
	f = f * f * (1.6 - 0.6 * f);
	if (COLOR.a < 0.75) {
		// a room with a light on: to its walls and no farther
		vec2 e = 0.5 - abs(UV - 0.5);
		f = (0.55 + 0.45 * clamp(1.0 - d * 0.75, 0.0, 1.0)) * step(0.0, min(e.x, e.y));
		if (COLOR.a < 0.4) {
			// (refined: from the lamp in its middle, and the corners stay dim)
			f = (0.26 + 0.92 * pow(clamp(1.0 - d * 0.72, 0.0, 1.0), 1.5)) * step(0.0, min(e.x, e.y));
		}
	}
	COLOR = vec4(COLOR.rgb * f, 1.0);
}
