// The land and its water, over the whole county.
shader_type canvas_item;

#include "light.gdshaderinc"

uniform sampler2D water : filter_linear, repeat_disable; // 0 land, 0.5 water, 1 deep water
uniform vec2 size = vec2(24000.0); // m
uniform float ppm = 0.05;

float dice(vec2 p) {
	p = fract(p * vec2(0.1031, 0.1130));
	p += dot(p, p.yx + 33.33);
	return fract((p.x + p.y) * p.x * 17.0);
}

void fragment() {
	vec2 m = UV * size;
	// fields: patches of slightly different greens and browns
	vec2 plot = floor(m / vec2(420.0, 310.0) + vec2(dice(floor(m.yy / 310.0)), 0.0));
	float d = dice(plot + 7.0);
	vec3 land = mix(vec3(0.33, 0.37, 0.25), vec3(0.42, 0.41, 0.29), d);
	land = mix(vec3(0.36, 0.385, 0.265), land, smoothstep(0.008, 0.05, ppm) * 0.8);
	// (its squares are 100 m or so: soften their corners)
	vec2 o = 0.6 / vec2(textureSize(water, 0));
	float w = (texture(water, UV + o).r + texture(water, UV - o).r
			+ texture(water, UV + vec2(o.x, -o.y)).r + texture(water, UV + vec2(-o.x, o.y)).r) * 0.5;
	vec3 sea = mix(vec3(0.24, 0.38, 0.46), vec3(0.17, 0.30, 0.40), smoothstep(1.0, 2.0, w));
	vec3 c = mix(land, sea, smoothstep(0.36, 0.44, w));
	COLOR = vec4(daylight(c, 0.0), 1.0);
}
