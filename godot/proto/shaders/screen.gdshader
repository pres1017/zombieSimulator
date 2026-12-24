shader_type canvas_item;
render_mode unshaded;
// The small picture on the large screen: hard pixels, a little contrast, a little less color where
// it is dark, darker corners.
uniform float night = 0.0;
uniform vec2 pixels = vec2(400.0, 800.0);

float bayer(ivec2 p) {
	int x = p.x & 3;
	int y = p.y & 3;
	int m[16] = {0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5};
	return (float(m[y * 4 + x]) + 0.5) / 16.0;
}

void fragment() {
	vec3 c = texture(TEXTURE, UV).rgb;
	ivec2 p = ivec2(UV / TEXTURE_PIXEL_SIZE);
	// few steps of light, the ones between them mixed by a pattern
	float steps = 34.0;
	c = floor(c * steps + bayer(p)) / steps;
	c = mix(c, c * c * (3.0 - 2.0 * c), 0.22);
	vec2 d = SCREEN_UV - 0.5;
	c *= 1.0 - dot(d, d) * (0.34 + 0.35 * night);
	COLOR = vec4(c, 1.0);
}
