#include "res://proto/shaders/person.gdshaderinc"

float swell(vec3 p, vec3 c, float r) {
	vec3 d = (p - c) / r;
	return exp(-dot(d, d));
}

// What has become of their shape, before they are given a pose: hair in tufts; and a brute is grown over on one side,
// with a hump, an arm like a trunk and a head that is no longer round.
void unmade(float variant, inout vec3 v, vec3 n) {
	float tall = TALL[int(who.x + 0.5)];
	vec3 p = rest;
	if (part > 0.5 && part < 1.5 && variant != 1.0) {
		vec3 k = floor(p * 61.0 + seed * 9.0);
		float tuft = fract(sin(dot(k, vec3(12.99, 78.23, 37.72))) * 43758.5);
		v += (n * (tuft - 0.25) * 0.030 + vec3(tuft - 0.5, -0.6 * tuft, 0.3 * tuft) * 0.022) * tall;
	}
	if (variant == 1.0) {
		float s = seed > 0.5 ? 1.0 : -1.0;
		float arm = smoothstep(0.11, 0.17, p.x * s) * (1.0 - smoothstep(0.36, 0.44, p.x * s));
		float out_ = 0.050 * swell(p, vec3(s * 0.085, 0.825, -0.02), 0.075) + 0.022 * swell(p, vec3(-s * 0.07, 0.80, -0.04), 0.06)
				+ 0.026 * swell(p, vec3(0.0, 0.845, 0.0), 0.040) + 0.020 * swell(p, vec3(0.0, 0.62, 0.04), 0.10) + 0.021 * arm
				+ 0.030 * swell(p, vec3(s * 0.045, 0.965, -0.01), 0.032) + 0.016 * swell(p, vec3(s * 0.03, 0.885, 0.03), 0.024)
				+ 0.013 * swell(p, vec3(-s * 0.08, 0.40, 0.02), 0.05);
		v += n * out_ * tall;
		v.y -= 0.018 * tall * swell(p, vec3(0.0, 0.875, 0.05), 0.022);
	}
}

void vertex() {
	who = INSTANCE_CUSTOM;
	undead = who.w > 1.5 ? 1.0 : 0.0;
	// (as what kind of them: one of the many, a brute, a howler, a lurker, a runner)
	float variant = undead > 0.5 ? floor(who.w * 0.5) - 1.0 : 0.0;
	variant_ = variant;
	who.w = 1.0 - (undead > 0.5 ? who.w - 2.0 - variant * 2.0 : who.w);
	made_out = MODEL_MATRIX[2].y;
	part = CUSTOM0.w;
	seed = fract(COLOR.x * 0.37 + COLOR.y * 0.21 + COLOR.z * 0.13 + MODEL_MATRIX[1].y * 53.0);
	rest = VERTEX / TALL[int(who.x + 0.5)];
	vec3 v = VERTEX;
	vec3 n = NORMAL;
	if (undead > 0.5) {
		unmade(variant, v, n);
	}
	stand(MODEL_MATRIX, CUSTOM0, who, 1.0 + (seed - 0.5) * 0.14 + (variant == 1.0 ? 0.35 : 0.0), v, n);
	at = v;
	facing = n;
	tint = part < 3.5 ? dye(COLOR[int(part + 0.5)]) : vec3(1.0);
	float g = dot(tint, vec3(0.3, 0.5, 0.2));
	if (undead > 0.5) { // no blood goes round in them any more, and nobody washes what they wear
		if (part < 0.5) {
			tint = mix(vec3(g), vec3(0.56, 0.60, 0.50), 0.72);
			tint = variant == 1.0 ? vec3(0.27, 0.215, 0.22) : variant == 2.0 ? vec3(0.90, 0.92, 0.86) : variant == 3.0 ? vec3(0.17, 0.21, 0.25)
					: variant == 4.0 ? vec3(0.62, 0.18, 0.14) : tint;
		} else if (part > 1.5 && part < 3.5) {
			tint = mix(tint, vec3(g) * vec3(0.95, 0.88, 0.76), 0.58) * (variant == 3.0 ? 0.4 : 0.72);
		} else {
			tint *= 0.8;
		}
	} else if (part > 1.5 && part < 3.5) { // cloth that has been washed: still theirs, only less loud
		tint = mix(vec3(g), tint, 0.70) * 0.92 + 0.015;
	}
	if (UV.x < 0.0) { // what they hold: iron and wood
		tint = UV.x > -1.5 ? vec3(0.13, 0.13, 0.15) : vec3(0.36, 0.24, 0.15);
	}
	VERTEX = (inverse(MODEL_MATRIX) * vec4(v, 1.0)).xyz;
	vec4 seen = VIEW_MATRIX * vec4(v, 1.0);
	ahead = -seen.z;
	POSITION = PROJECTION_MATRIX * seen;
#ifdef HIDDEN
	// (only what stands well before them hides them, and not their own arm)
	vec4 nearer = PROJECTION_MATRIX * (seen + vec4(0.0, 0.0, 0.9, 0.0));
	POSITION.z = nearer.z / nearer.w * POSITION.w;
#endif
}

void fragment() {
	bool lies = false;
	// (torn out: there is the scalp. A brute has none left)
	bool bald = undead > 0.5 && part > 0.5 && part < 1.5 && (variant_ == 1.0 || cloud(rest.xz * 52.0 + rest.y * 31.0 + seed * 71.0) > 0.62);
	vec4 p = UV.x < 0.0 ? vec4(0.5, 0.5, 0.5, 1.0) : texture(cloth, UV);
#ifdef HIDDEN
	float shown = made_out > 0.5 ? 0.80 : 0.34;
	if (p.a < 0.45 || who.w * shown < grille(FRAGCOORD.xy)) {
#else
	p.a = bald ? 1.0 : p.a;
	if (p.a < 0.45 || who.w < grille(FRAGCOORD.xy)) {
#endif
		discard;
	}
	vec3 light_ = made_out < 0.5 ? vec3(0.0) : made_out < 1.5 ? vec3(0.60, 0.02, 0.05) : made_out < 2.5 ? vec3(1.0, 0.13, 0.06) : vec3(1.0, 0.84, 0.16);
#ifdef HIDDEN
	if (made_out > 0.5) {
		ALBEDO = light_;
	} else {
#else
	{
#endif
	vec3 c = p.rgb * 2.0 * tint;
	c = bald ? vec3(0.36, 0.29, 0.28) * (0.7 + 0.6 * p.g) : c;
	bool eyes = part > 3.5 && rest.y > 0.88;
	// what days outside do to cloth and skin, and what was spilled on it: in patches that belong to the body
	float dirt = cloud(rest.xy * vec2(19.0, 15.0) + rest.z * 23.0 + seed * 31.0) * 0.6 + cloud(rest.zy * vec2(41.0, 37.0) + seed * 17.0) * 0.4;
	float red = 0.0;
	if (who.y > 0.0 && !eyes) {
		// (at the mouth, down the front and on the hands first)
		float near = 0.34 * (1.0 - smoothstep(0.02, 0.11, length((rest - vec3(0.0, 0.88, 0.07)) * vec3(1.0, 0.75, 1.0)))) + 0.10 * smoothstep(0.0, 0.05, rest.z) * smoothstep(0.45, 0.8, rest.y)
				+ 0.18 * smoothstep(0.30, 0.38, abs(rest.x));
		red = smoothstep(0.80 - 0.22 * who.y, 0.88 - 0.20 * who.y, dirt + near * (0.4 + 0.6 * undead));
	}
	if (undead > 0.5) {
		c *= 0.62 + 0.62 * smoothstep(0.28, 0.72, dirt);
		if (part < 0.5) { // veins, and the eyes sunken in
			c = mix(c, vec3(0.30, 0.27, 0.30), 0.55 * smoothstep(0.055, 0.02, length((rest.xy - vec2(sign(rest.x) * 0.019, 0.932)) * vec2(1.0, 1.4))) * step(0.03, rest.z));
		}
		if (variant_ == 1.0 && part < 1.5) { // raw where the skin has split, and one eye grown over
			float split_ = cloud(rest.xy * vec2(33.0, 27.0) + rest.z * 29.0 + seed * 53.0);
			c = mix(c, vec3(0.34, 0.075, 0.065), smoothstep(0.62, 0.70, split_));
			c = mix(c, vec3(0.10, 0.025, 0.03), smoothstep(0.022, 0.012, length((rest.xy - vec2(0.0, 0.878)) * vec2(0.8, 0.9))) * step(0.03, rest.z));
		}
		c = eyes ? (variant_ == 1.0 && rest.x * (seed - 0.5) > 0.0 ? vec3(0.20, 0.05, 0.05) : vec3(0.86, 0.84, 0.70)) : c;
	}
	c = mix(c, vec3(0.25, 0.040, 0.036) * (0.6 + 0.8 * p.g), red * 0.86);
	vec3 n = normalize(facing);
	vec3 l = ambient * (0.84 + 0.30 * n.y) * (1.0 + 0.55 * night) + sun_color * max(dot(n, sun_dir), 0.0) * 0.72;
	// (a lamp hangs over them: from above, and from the side it is on)
	vec3 lamp = lamp_light(vec3(at.x, 1.0, at.z), n * 0.8);
	l += min(lamp * (0.92 + 0.62 * n.y), vec3(1.05, 0.95, 0.85));
	// the moon along whatever is turned from the eye, or they are lost against the ground
	vec3 to = normalize(at - eye);
	float rim = pow(1.0 - abs(dot(n, to)), 2.0);
	l += vec3(0.20, 0.25, 0.40) * night * rim * smoothstep(-0.3, 0.7, n.y);
	c *= l * mix(0.72, 0.86, night);
	// (white cloth is no lamp: it stays below the paint on the road)
	float most = max(c.r, max(c.g, c.b));
	c *= most > 0.45 ? (0.45 + 0.24 * (1.0 - exp((0.45 - most) / 0.24))) / most : 1.0;
	c = mix(c, light_, made_out > 0.5 ? 0.18 + 0.75 * smoothstep(0.35, 0.75, rim) : 0.0);
	c += eyes && undead > 0.5 ? vec3(0.10, 0.10, 0.07) * night : vec3(0.0);
	ALBEDO = through_air(c, ahead, 1.0);
	}
}
