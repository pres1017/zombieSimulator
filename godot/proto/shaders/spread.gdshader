shader_type canvas_item;
// Where the undead have been, over the land (playback.gd): red is how long, by square, and green how many
// are there now.

uniform sampler2D squares : filter_nearest, repeat_disable;
uniform float shades = 64.0;

// (as Playback.red)
vec4 red(float h) {
	vec4 brief = vec4(0.60, 0.20, 0.15, 0.42);
	vec4 day = vec4(0.70, 0.06, 0.05, 0.90);
	vec4 weeks = vec4(0.23, 0.0, 0.025, 1.0);
	return h < 0.55 ? mix(brief, day, h / 0.55) : mix(day, weeks, (h - 0.55) / 0.45);
}

void fragment() {
	vec2 one = 1.0 / vec2(textureSize(squares, 0));
	vec2 s = texture(squares, UV).rg * 255.0;
	float glow = 0.0;
	float near = 0.0;
	float all = 0.0;
	for (int y = -2; y <= 2; y++) {
		for (int x = -2; x <= 2; x++) {
			vec2 off = vec2(float(x), float(y));
			vec2 t = texture(squares, UV + off * one).rg;
			float w = exp(-dot(off, off) * 0.9);
			glow += t.g * w;
			near += t.r * 255.0 * w;
			all += w;
		}
	}
	// the land, gone gray
	vec4 c = vec4(0.085, 0.10, 0.12, 0.70);
	// (one square blends a little into those beside it)
	float h = max(s.r, near / all) / shades;
	vec4 r = red(h);
	r.a *= s.r > 0.0 ? 1.0 : smoothstep(0.0, 0.05, h);
	c = vec4(mix(c.rgb, r.rgb, r.a), max(c.a, r.a));
	// embers where they stand now: bright where many do
	float now = 1.0 - exp(-glow * 11.0);
	c.rgb += vec3(0.85, 0.30, 0.10) * now * (s.g > 0.0 ? 0.45 : 0.15);
	c.a = max(c.a, now * 0.8);
	COLOR = c;
}
