// Everything that moves, a square each: INSTANCE_CUSTOM = what it is (0 one of the living, 1 of the
// undead, 2 a car, 3 a square of the overview), a number of its own, its state, whether it is chosen.
shader_type canvas_item;

#include "light.gdshaderinc"

varying vec2 at; // -1 to 1
varying flat vec4 what;

void vertex() {
	at = VERTEX * 2.0;
	what = INSTANCE_CUSTOM;
}

void fragment() {
	vec4 c = COLOR;
	vec3 ink = vec3(0.09, 0.08, 0.08);
	float r = length(at);
	float px = max(fwidth(at.x) + fwidth(at.y), 0.001) * 0.5;
	if (what.x > 2.5) {
		c.a *= smoothstep(1.0, 0.1, r);
	} else if (what.x > 1.5) {
		// a car: a cabin, and its lights when it moves at night
		vec2 q = abs(at);
		float d = max(q.x, q.y) - 0.92;
		c.rgb = daylight(c.rgb, 0.35);
		c.rgb = mix(c.rgb, ink, 0.55 * step(q.x, 0.45) * step(q.y, 0.66));
		c.rgb = mix(c.rgb, vec3(1.0, 0.95, 0.7), what.z * night * smoothstep(0.55, 0.9, at.x));
		c.rgb = mix(c.rgb, vec3(1.0, 0.25, 0.2), what.z * night * smoothstep(-0.7, -0.95, at.x));
		c.a *= smoothstep(px, -px, d);
	} else {
		float body = 0.62;
		float d = r - body;
		if (what.x > 0.5) {
			// the undead: a ragged outline; those that crawl lie flat
			float a = atan(at.y, at.x);
			vec2 p = vec2(at.x, at.y * (1.0 + what.z * 0.9));
			d = length(p) - body * (0.86 + 0.20 * sin(a * 3.0 + what.y * 6.3) * sin(a * 5.0));
		}
		float inside = smoothstep(px, -px, d);
		float rim = smoothstep(px, -px, d - 0.16);
		vec3 skin = daylight(c.rgb, 0.7);
		float a = max(inside, rim * 0.85) * c.a;
		c.rgb = mix(ink, skin, inside);
		float ring = smoothstep(0.13 + px, 0.13 - px, abs(r - 0.86)) * what.w;
		c.rgb = mix(c.rgb, vec3(1.0, 0.97, 0.75), ring);
		c.a = max(a, ring);
	}
	COLOR = c;
}
