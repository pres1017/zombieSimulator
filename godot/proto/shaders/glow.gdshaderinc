// Somebody's outline and a glow about it; from farther away a round light.
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/sprite.gdshaderinc"
uniform sampler2D shades : filter_nearest, repeat_disable;
uniform float larger = 1.0;
uniform float pixel = 1.0; // m
uniform float whole = 0.0; // whether their feet keep to whole pixels
uniform float rise = 1.0; // the sine of how steeply the camera looks down
varying flat vec4 who; // a cell of the figures' picture or -1, which of the three, 0, how much there is not of them
varying vec2 in_cell;
const float MORE = 1.9; // so much larger than a figure's picture is what it shines on

void vertex() {
	who = INSTANCE_CUSTOM;
	vec3 foot = MODEL_MATRIX[3].xyz;
	vec3 p = foot;
	if (who.x < 0.0) {
		float r = max(pixel * 5.0, 1.5);
		in_cell = VERTEX.xy * 2.0;
		p.xz += across * VERTEX.x * r + vec2(across.y, -across.x) * VERTEX.y * r / rise;
		p.y = foot.y + 1.0;
	} else {
		float size = length(MODEL_MATRIX[0].xyz) * larger;
		in_cell = (UV - 0.5) * MORE + 0.5;
		// (as high on the screen as `figure.gdshaderinc` has it: what lies below the feet lies on the ground)
		p += vec3(across.x, 0.0, across.y) * VERTEX.x * 1.6 * MORE * size;
		float up = mix(-0.45 * rise, 1.6666, VERTEX.y * MORE + 0.5) * size;
		if (up > 0.0) {
			p.y = foot.y + up * stretch;
		} else {
			p += vec3(-across.y, 0.0, across.x) * -up / rise;
			p.y = foot.y + 0.03;
		}
	}
	VERTEX = (VIEW_MATRIX * vec4(p, 1.0)).xyz;
	VERTEX.z += 0.9; // (a little nearer than the figure itself)
	POSITION = PROJECTION_MATRIX * vec4(VERTEX, 1.0);
	if (whole > 0.5 && who.x >= 0.0) {
		vec4 at = PROJECTION_MATRIX * VIEW_MATRIX * vec4(foot, 1.0);
		vec2 px = (at.xy * 0.5 + 0.5) * VIEWPORT_SIZE;
		POSITION.xy += (floor(px) + 0.5 - px) * 2.0 / VIEWPORT_SIZE;
	}
}

float body(vec2 at) {
	if (at.x <= 0.01 || at.x >= 0.99 || at.y <= 0.01 || at.y >= 0.99) {
		return 0.0;
	}
	vec2 uv = (vec2(mod(who.x, 32.0), floor(who.x / 32.0)) + at) / vec2(32.0, 80.0);
	return step(0.5, textureLod(shades, uv, 0.0).a);
}

void fragment() {
	// the many dark red, the few bright red, the living yellow
	vec3 c = who.y < 0.5 ? vec3(0.60, 0.02, 0.05) : (who.y < 1.5 ? vec3(1.0, 0.13, 0.06) : vec3(1.0, 0.84, 0.16));
	float there = 1.0 - who.w;
	float a;
	if (who.x < 0.0) {
		float r = length(in_cell);
		a = r > 1.0 ? 0.0 : mix(0.95, 0.0, smoothstep(0.35, 1.0, r));
	} else {
		float me = body(in_cell);
		float edge = 0.0;
		float glow = 0.0;
		for (int k = 0; k < 12; k++) {
			float t = float(k) * 0.5236;
			vec2 d = vec2(cos(t), sin(t) * 0.75); // (a cell is higher than it is wide)
			edge = max(edge, body(in_cell + d * 0.03));
			glow += body(in_cell + d * 0.09) * 0.55 + body(in_cell + d * 0.19) * 0.45;
		}
		glow = clamp(glow / 4.5, 0.0, 1.0);
#ifdef HIDDEN
		a = max(max(me * 0.80, edge * 0.95), glow * 0.65);
#else
		a = me > 0.5 ? 0.0 : max(edge * 0.95, glow * 0.75);
#endif
	}
	ALBEDO = out_of_screen(c);
	ALPHA = a * there;
	if (ALPHA < 0.02) {
		discard;
	}
}
