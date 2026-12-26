shader_type canvas_item;
render_mode unshaded;
// The small picture on the large screen: hard pixels, a little contrast, a little less color where
// it is dark, darker corners.
uniform float night = 0.0;
uniform vec2 pixels = vec2(400.0, 800.0);
// How many pixels of the screen one of the picture's takes, where that is not a whole number; or 0.
uniform float parts = 0.0;

float bayer(ivec2 p) {
	int x = p.x & 3;
	int y = p.y & 3;
	int m[16] = {0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5};
	return (float(m[y * 4 + x]) + 0.5) / 16.0;
}

// few steps of light, the ones between them mixed by a pattern
vec3 stepped(vec3 c, ivec2 p) {
	float steps = 34.0;
	return floor(c * steps + bayer(p)) / steps;
}

void fragment() {
	vec3 c;
	if (parts > 0.0) {
		// (all of them the same size: only the one pixel of the screen that two of them share is a mixture)
		vec2 at = UV / TEXTURE_PIXEL_SIZE - 0.5;
		ivec2 p = ivec2(floor(at));
		vec2 w = clamp((fract(at) - 0.5) * parts + 0.5, 0.0, 1.0);
		ivec2 most = textureSize(TEXTURE, 0) - 1;
		vec3 of[4];
		for (int n = 0; n < 4; n++) {
			ivec2 q = clamp(p + ivec2(n & 1, n >> 1), ivec2(0), most);
			of[n] = stepped(texelFetch(TEXTURE, q, 0).rgb, q);
		}
		c = mix(mix(of[0], of[1], w.x), mix(of[2], of[3], w.x), w.y);
	} else {
		c = stepped(texture(TEXTURE, UV).rgb, ivec2(UV / TEXTURE_PIXEL_SIZE));
	}
	c = mix(c, c * c * (3.0 - 2.0 * c), 0.22);
	vec2 d = SCREEN_UV - 0.5;
	c *= 1.0 - dot(d, d) * (0.34 + 0.35 * night);
	COLOR = vec4(c, 1.0);
}
