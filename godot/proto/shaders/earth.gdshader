shader_type spatial;
render_mode unshaded, cull_disabled;
// The ground of the whole county, from the picture of what grows where (rust proto/land.rs).
#include "res://proto/shaders/air.gdshaderinc"
uniform sampler2D cover : filter_nearest, repeat_disable;
uniform sampler2DArray surfaces : filter_nearest_mipmap, repeat_enable;
uniform vec2 size = vec2(1000.0);  // m
uniform vec2 cells = vec2(10.0);
uniform float ppm = 1.0;          // pixels of the picture to the meter
uniform float time = 0.0;
varying vec3 at;

void vertex() {
	at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

float grain(vec2 p, float layer) {
	return dot(texture(surfaces, vec3(p, layer)).rgb, vec3(0.3333));
}

void fragment() {
	vec2 p = at.xz;
	// edges wander: nothing out there ends in steps
	vec2 w = vec2(grain(p / 900.0, 9.0) + grain(p / 230.0, 2.0) * 0.6, grain(p.yx / 900.0 + 0.4, 9.0) + grain(p.yx / 230.0, 2.0) * 0.6) - 1.27;
	vec2 q = p + w * 46.0;
	bool inside = p.x > 0.0 && p.x < size.x && p.y < 0.0 && p.y > -size.y;
	vec2 uv = vec2(q.x / size.x, (q.y + size.y) / size.y);
	int k = inside ? int(texture(cover, clamp(uv, vec2(0.0), vec2(1.0))).r * 255.0 / 32.0 + 0.5) : 0;
	// what repeats at every closeness, so that no view is bare: the same picture at two sizes near
	// that of the screen's pixels
	float z = log2(1.0 / (ppm * 3.0));
	float a = exp2(floor(max(z, 0.0)));
	float g = mix(grain(p / (64.0 * a / 3.0), 9.0), grain(p / (64.0 * a * 2.0 / 3.0), 9.0), fract(max(z, 0.0)));
	float far = smoothstep(1.2, 0.25, ppm);
	vec3 c;
	float layer = 9.0;
	vec2 su = p * 0.25;
	if (k == 0) { c = vec3(0.415, 0.415, 0.250); }
	else if (k == 1) { c = vec3(0.400, 0.425, 0.255); }
	else if (k == 2) { c = mix(vec3(0.330, 0.320, 0.190), vec3(0.170, 0.225, 0.130), far); layer = 24.0; }
	else if (k == 3) { c = vec3(0.440, 0.490, 0.255); layer = 14.0; su = vec2(p.x * 0.85 + p.y * 0.52, p.y * 0.85 - p.x * 0.52) * 0.25; }
	else if (k == 4) { c = vec3(0.505, 0.405, 0.275); layer = 15.0; su = vec2(p.x * 0.85 + p.y * 0.52, p.y * 0.85 - p.x * 0.52) * 0.25; }
	else if (k == 5) { c = vec3(0.590, 0.520, 0.320); layer = 10.0; }
	else { c = k == 7 ? vec3(0.090, 0.190, 0.280) : vec3(0.130, 0.250, 0.330); layer = 25.0; su += vec2(time * 0.02, time * 0.012); }
	vec3 near_c = c * texture(surfaces, vec3(su, layer)).rgb * 1.22;
	float rough = k == 2 ? 1.5 : (k >= 6 ? 0.10 : 0.62);
	vec3 far_c = c * (1.0 + (g - 0.72) * rough * 1.6);
	c = mix(near_c, far_c, far);
	if (k < 2) { // worn and dried out in places, the more so where nobody waters it
		float dry = grain(p / 61.0 + 0.3, 9.0) * 0.55 + grain(p / 17.0, 2.0) * 0.45 + (grain(p.yx / 5.0, 9.0) - 0.72) * 0.35;
		c = mix(c, c * vec3(1.38, 1.14, 0.98), smoothstep(k == 0 ? 0.70 : 0.76, 0.90, dry) * 0.55);
	}
	if (refined > 0.5 && k < 6) {
		// grass is never one lawn: clover, thin places, a path worn by feet
		float f = 1.0 - far;
		float clump = grain(p / 11.0 + 0.2, 9.0) * 0.6 + grain(p.yx / 4.3, 2.0) * 0.4;
		c *= 1.0 + (clump - 0.76) * 0.95 * f;
		c = mix(c, c * vec3(0.80, 0.95, 0.80), smoothstep(0.78, 0.90, grain(p / 7.0 + 0.7, 9.0)) * 0.6 * f);
		c = mix(c, vec3(0.42, 0.34, 0.24) * (0.7 + 0.5 * clump), smoothstep(0.845, 0.93, grain(p.yx / 23.0 + 0.1, 9.0) * 0.6 + clump * 0.4) * 0.55 * f);
	}
	if (era > 0.5) { // (a dry year: olive and straw)
		c = mix(vec3(dot(c, vec3(0.30, 0.55, 0.15))) * vec3(1.05, 1.0, 0.80), c, 0.58) * 0.95;
	}
	// broad light and dark over the land
	c *= 0.90 + 0.28 * (grain(p / 2600.0, 2.0) - 0.45);
	// beyond the county's line the map goes dark
	vec2 over = max(-vec2(p.x, -p.y), vec2(p.x, -p.y) - size);
	float past = max(over.x, over.y);
	if (!inside) {
		c = mix(vec3(dot(c, vec3(0.33))), vec3(0.12, 0.17, 0.19), 0.72) * 0.62;
	}
	if (abs(past) < 1.1 / ppm && ppm < 0.3) {
		c = vec3(0.86, 0.80, 0.60);
	}
	ALBEDO = through_air(in_air(c, vec3(at.x, 0.0, at.z), vec3(0.0, 1.0, 0.0)), -VERTEX.z, 0.0);
	if (chart > 0.0) {
		vec3 ink = k == 2 ? vec3(0.105, 0.205, 0.140) : (k >= 6 ? vec3(0.115, 0.215, 0.300) : (k >= 4 ? vec3(0.068, 0.125, 0.100) : vec3(0.050, 0.098, 0.084)));
		ink *= 0.88 + 0.22 * g;
		if (!inside) {
			ink = vec3(0.026, 0.045, 0.048);
		}
		if (abs(past) < 1.1 / ppm) {
			ink = vec3(0.62, 0.62, 0.50);
		}
		ALBEDO = mix(ALBEDO, ink, chart);
	}
}
