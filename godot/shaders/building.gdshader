// Buildings: what they are by their color, and what goes on in them from a small picture with a
// pixel for each (`Snap::houses`): power, broken in, the living, the undead inside and outside.
shader_type canvas_item;

#include "light.gdshaderinc"

uniform sampler2D states : filter_nearest, repeat_disable;
uniform float ppm = 0.05;
varying vec2 at; // m from its middle
varying flat vec2 size;
varying flat vec4 how; // light in the windows, broken in, undead inside, undead at the doors
varying flat float kind;

void vertex() {
	int id = int(INSTANCE_CUSTOM.x + 0.5);
	ivec4 s = ivec4(texelFetch(states, ivec2(id & 255, id >> 8), 0) * 255.0 + 0.5);
	size = max(INSTANCE_CUSTOM.yz, vec2(1.6 / ppm));
	kind = INSTANCE_CUSTOM.w;
	how = vec4((s.r & 5) != 0 && s.g > 0 ? 1.0 : 0.0, (s.r & 2) != 0 ? 1.0 : 0.0,
			min(float(s.b), 6.0) / 6.0, min(float(s.a), 10.0) / 10.0);
	at = VERTEX * (size + 4.0 / ppm);
	VERTEX = at;
}

vec3 roof(int k) {
	if (k == 0) return vec3(0.70, 0.62, 0.53); // homes
	if (k == 1) return vec3(0.62, 0.47, 0.36); // farms
	if (k == 2) return vec3(0.78, 0.66, 0.36); // shops
	if (k == 3) return vec3(0.90, 0.90, 0.88); // hospital, clinics
	if (k == 4) return vec3(0.76, 0.47, 0.36); // schools
	if (k == 5) return vec3(0.83, 0.81, 0.70); // churches
	if (k == 6) return vec3(0.56, 0.58, 0.60); // works, offices
	if (k == 7) return vec3(0.42, 0.52, 0.72); // police, fire
	return vec3(0.60, 0.57, 0.50);
}

void fragment() {
	vec2 q = abs(at) - size * 0.5;
	float d = (max(q.x, q.y)) * ppm; // pixels from the wall
	vec3 c = roof(int(kind + 0.5));
	c *= at.y > 0.0 ? 0.90 : 1.0; // two sides of a roof
	c = daylight(c, 0.0);
	float edge = smoothstep(-2.0, -0.5, d) * smoothstep(0.3, 1.6, ppm);
	c = mix(c, c * 0.62, edge);
	// lights go on where there is power and somebody
	float lit = how.x * night;
	c = mix(c, vec3(1.0, 0.82, 0.48), lit * 0.75 * smoothstep(1.0, -3.0, d));
	// broken in: dark, and a red edge; the undead at the doors: a red glow around it
	c = mix(c, vec3(0.30, 0.10, 0.08), max(how.y * 0.35, how.z * 0.6));
	c = mix(c, vec3(0.85, 0.20, 0.14), how.y * smoothstep(-2.5, -1.0, d));
	float body = smoothstep(0.5, -0.5, d);
	float glow = max(lit * 0.25, how.w * 0.8) * smoothstep(2.0, 0.5, d);
	vec3 aura = how.w > 0.0 ? vec3(0.86, 0.18, 0.12) : vec3(1.0, 0.8, 0.45);
	COLOR = vec4(mix(aura, c, body), max(body, glow) * smoothstep(0.045, 0.09, ppm));
}
