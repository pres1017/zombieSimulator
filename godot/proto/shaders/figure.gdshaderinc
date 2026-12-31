// People and the undead (from close by), and dots for them (from far away).
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/sprite.gdshaderinc"
#include "res://proto/shaders/grille.gdshaderinc"
uniform sampler2D shades : filter_nearest_mipmap, repeat_disable;
uniform sampler2D parts : filter_nearest_mipmap, repeat_disable;
uniform sampler2D palette : filter_nearest, repeat_disable;
uniform float larger = 1.0;
uniform float pixel = 1.0; // m
uniform float whole = 0.0; // whether their feet keep to whole pixels
uniform float rise = 1.0; // the sine of how steeply the camera looks down
varying flat vec4 who;
varying flat vec3 skin;
varying flat vec3 hair;
varying flat vec3 top;
varying flat vec3 below;
varying flat vec3 foot;
varying flat float there;

vec3 dye(float k) {
	return texelFetch(palette, ivec2(int(k + 0.5), 0), 0).rgb;
}

varying float ahead; // m before the eye
void vertex() {
	who = INSTANCE_CUSTOM;
	// (two numbers in one: whether undead, and how much there is not of them)
	bool undead = who.w > 1.5;
	// (and as what kind of them: one of the many, a brute, a howler, a lurker, a runner)
	float variant = undead ? floor(who.w * 0.5) - 1.0 : 0.0;
	there = 1.0 - (undead ? who.w - 2.0 - variant * 2.0 : who.w);
	foot = MODEL_MATRIX[3].xyz;
	vec3 p = foot;
	if (who.x < 0.0) {
		float r = pixel * (who.y == 1.0 ? 2.0 : (who.y >= 3.0 ? 1.0 : 1.5)) * (1.0 + who.z * 1.5);
		// (flat on the ground, but of one size on the screen from wherever one looks)
		p.xz += across * VERTEX.x * r + vec2(across.y, -across.x) * VERTEX.y * r / rise;
		p.y = who.y == 1.0 ? 1.2 : (who.y == 4.0 ? 0.4 : 0.8);
	} else {
		float size = length(MODEL_MATRIX[0].xyz) * larger;
		vec2 q = vec2(VERTEX.x * 1.6, (VERTEX.y + 0.5) * 2.1333 - 0.4666);
		p += vec3(across.x, 0.0, across.y) * q.x * size;
		p.y = foot.y + q.y * size * stretch;
		// the feet of the picture lie a little before the place itself
		p += vec3(-across.y, 0.0, across.x) * 0.45 * step(q.y, 0.0) * size;
		p.y = max(p.y, foot.y + 0.03);
		float k = who.x;
		UV = (vec2(mod(k, 32.0), floor(k / 32.0)) + UV) / vec2(32.0, 80.0);
		if (refined > 0.5) { // (no two are built alike)
			float build_ = hash(vec2(COLOR.x * 3.1 + COLOR.z * 1.7, COLOR.y * 2.3 + COLOR.w + fract(size * 37.0)));
			p.xz += across * q.x * size * (build_ - 0.5) * 0.20;
		}
		if (variant == 1.0) { // (as broad as it is tall)
			p.xz += across * q.x * size * 0.42;
		}
		skin = dye(COLOR.x);
		hair = dye(COLOR.y);
		top = dye(COLOR.z);
		below = dye(COLOR.w);
		if (undead) { // no blood goes round in them any more
			float g = dot(skin, vec3(0.3, 0.5, 0.2));
			skin = mix(vec3(g), vec3(0.60, 0.66, 0.52), 0.68);
			top = mix(top, vec3(dot(top, vec3(0.33))) * vec3(0.95, 0.88, 0.76), 0.62) * 0.80;
			below = mix(below, vec3(dot(below, vec3(0.33))) * vec3(0.95, 0.88, 0.76), 0.5) * 0.74;
			hair *= 0.8;
			// the few have the colors of their portraits (sim-host, proto::face)
			if (variant == 1.0) {
				skin = vec3(0.40, 0.29, 0.34);
				hair = skin * 0.8;
			} else if (variant == 2.0) {
				skin = vec3(0.98, 0.99, 0.94);
			} else if (variant == 3.0) {
				skin = vec3(0.15, 0.19, 0.23);
				hair = skin * 0.7;
				top = top * 0.4 + 0.02;
				below = below * 0.4 + 0.02;
			} else if (variant == 4.0) {
				skin = vec3(0.68, 0.17, 0.13);
			}
		} else {
			top = mix(vec3(dot(top, vec3(0.33))), top, 1.18) * 1.06;
			if (refined > 0.5) { // cloth that has been washed: still theirs, only less loud
				float g = dot(top, vec3(0.33));
				top = mix(vec3(g), top, 0.66) * 0.93 + 0.02;
				below = mix(vec3(dot(below, vec3(0.33))), below, 0.80);
				skin = mix(vec3(dot(skin, vec3(0.33))), skin, 0.88) * 0.95;
			}
		}
	}
	VERTEX = (VIEW_MATRIX * vec4(p, 1.0)).xyz;
	VERTEX.z += 0.7; // (nearer, which without perspective is the same place: no arm sticks in a wall)
	ahead = -VERTEX.z;
	POSITION = PROJECTION_MATRIX * vec4(VERTEX, 1.0);
	if (whole > 0.5 && who.x >= 0.0) {
		vec4 at = PROJECTION_MATRIX * VIEW_MATRIX * vec4(foot, 1.0);
		vec2 px = (at.xy * 0.5 + 0.5) * VIEWPORT_SIZE;
		POSITION.xy += (floor(px) + 0.5 - px) * 2.0 / VIEWPORT_SIZE;
	}
}

void fragment() {
#ifdef HIDDEN
	// (those who walk behind a house are shown, not those who lie dead there, but for the one followed)
	float pose = mod(floor(who.x / 8.0), 106.0);
	if (who.x < 0.0 || (pose > 55.5 && pose < 58.5 && who.z <= 0.0) || there * 0.34 < grille(FRAGCOORD.xy)) {
#else
	if (there < grille(FRAGCOORD.xy)) {
#endif
		discard;
	}
	if (who.x < 0.0) {
		vec3 c = who.y == 1.0 ? vec3(0.93, 0.20, 0.13) : (who.y == 2.0 ? vec3(0.95, 0.42, 0.72)
				: (who.y == 4.0 ? vec3(0.46, 0.09, 0.08) : who.y == 3.0 ? mix(vec3(0.80, 0.70, 0.46), vec3(1.0, 0.76, 0.34), night) : vec3(0.96, 0.90, 0.74)));
		ALBEDO = out_of_screen(mix(c, vec3(1.0), who.z * 0.6));
	} else {
		vec4 s = texture(shades, UV);
		if (s.a < 0.5) {
			discard;
		}
		vec4 p = texture(parts, UV);
		vec3 c = skin * p.r + hair * p.g + top * p.b + below * (1.0 - p.a);
		c *= s.r * 1.3;
		c = mix(c, vec3(0.09, 0.075, 0.085), s.b);
		float blood = smoothstep(1.0 - who.y, 1.15 - who.y * 0.4, s.g) * (1.0 - s.b);
		c = mix(c, vec3(0.40, 0.06, 0.05) * s.r * 1.2, blood * 0.85);
		vec3 lamp = lamp_light(vec3(foot.x, 1.0, foot.z), vec3(0.0));
		// (by night the moon on heads and shoulders, or they are lost against the ground)
		vec3 l = ambient * (1.08 + 1.05 * night) + sun_color * 0.62 + min(lamp * 1.45, vec3(0.90, 0.82, 0.70))
				+ vec3(0.20, 0.25, 0.36) * night * smoothstep(0.62, 0.95, s.r);
		if (refined > 0.5) {
			// out of reach of any lamp one sees that something moves there, and not what: a shape against
			// the grass, with the moon on its head and shoulders
			float unlit = night * (1.0 - smoothstep(0.03, 0.30, max(lamp.r, lamp.g)));
			// (blood stays red: whether somebody is hurt has to be seen)
			l = mix(l, l * (0.92 + 0.5 * blood) + vec3(0.22, 0.28, 0.38) * smoothstep(0.55, 0.92, s.r), unlit);
			c = mix(c, vec3(dot(c, vec3(0.333))), unlit * 0.42 * (1.0 - blood));
		}
		ALBEDO = through_air(c * l, ahead, 1.0);
	}
}
