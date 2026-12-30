shader_type spatial;
render_mode unshaded, cull_disabled;
// Trees and undergrowth. What each is comes with it: which, how light, turned over.
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/sprite.gdshaderinc"
#include "res://proto/shaders/grille.gdshaderinc"
#include "res://proto/shaders/peep.gdshaderinc"
uniform float rows = 5.0; // of plants in the picture
uniform sampler2D pic : filter_nearest_mipmap, repeat_disable;
uniform float time = 0.0;
varying flat vec4 it;
varying flat vec3 foot;
varying float up;
varying vec3 at;

varying float ahead; // m before the eye
void vertex() {
	it = INSTANCE_CUSTOM;
	foot = MODEL_MATRIX[3].xyz;
	float size = length(MODEL_MATRIX[0].xyz);
	vec2 q = vec2(VERTEX.x, VERTEX.y + 0.5);
	up = q.y;
	vec3 p = foot + vec3(across.x, 0.0, across.y) * q.x * size;
	p.y = q.y * size * stretch;
	at = p;
	UV = clamp(vec2(it.z > 0.5 ? 1.0 - UV.x : UV.x, UV.y), 0.012, 0.988); // (none of the next picture)
	float k = it.x;
	UV = (vec2(mod(k, 4.0), floor(k / 4.0)) + UV) / vec2(4.0, rows);
	VERTEX = (VIEW_MATRIX * vec4(p, 1.0)).xyz;
	ahead = -VERTEX.z;
	POSITION = PROJECTION_MATRIX * vec4(VERTEX, 1.0);
}

void fragment() {
	vec4 c = texture(pic, UV);
	if (c.a < 0.5 || unveiled(at, VIEW_MATRIX, PROJECTION_MATRIX[3][3] < 0.5) < grille(FRAGCOORD.xy)) {
		discard;
	}
	vec3 lamp = lamp_light(vec3(foot.x, up * 5.0, foot.z), vec3(0.0));
	vec3 l = ambient + sun_color * (0.52 + 0.22 * up) + lamp * 1.2;
	ALBEDO = through_air(c.rgb * it.y * l * 1.12, ahead, at.y);
}
