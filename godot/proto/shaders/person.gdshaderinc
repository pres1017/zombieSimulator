// People and the undead as bodies (Phase 5): each vertex hangs on two bones, and where every bone is in every pose
// was worked out offline (art/people_pack.py), so a whole crowd is one call a figure. How the instance's matrix is
// used beyond its turn: proto/live.rs `Live::bodies`.
#include "res://proto/shaders/air.gdshaderinc"
#include "res://proto/shaders/grille.gdshaderinc"
#include "res://proto/shaders/peep.gdshaderinc"
uniform sampler2D poses : filter_nearest, repeat_disable;
uniform sampler2D cloth : filter_nearest_mipmap, repeat_disable;
uniform sampler2D palette : filter_nearest, repeat_disable;
uniform sampler2D surfaces_flat : filter_nearest_mipmap, repeat_enable;
uniform float larger = 1.0;
const float POSES = 138.0;
const float TALL[8] = { 1.77, 1.79, 1.73, 1.66, 1.63, 1.65, 1.24, 1.24 };
varying flat vec4 who; // figure, blood, chosen, what they are and how much there is not of them
varying flat vec3 tint;
varying flat float part; // 0 skin, 1 hair, 2 above, 3 below, 4 as it is
varying flat float made_out;
varying flat float undead;
varying flat float variant_;
varying flat float seed;
varying vec3 rest; // where on the body, 0 to 1 upwards
varying vec3 at;
varying vec3 facing;
varying float ahead;

vec3 dye(float k) {
	return texelFetch(palette, ivec2(int(k + 0.5), 0), 0).rgb;
}

mat4 bone(int b, int row) {
	vec4 x = texelFetch(poses, ivec2(b * 3, row), 0);
	vec4 y = texelFetch(poses, ivec2(b * 3 + 1, row), 0);
	vec4 z = texelFetch(poses, ivec2(b * 3 + 2, row), 0);
	return transpose(mat4(x, y, z, vec4(0.0, 0.0, 0.0, 1.0)));
}

// Where a vertex of theirs is, m from their feet, and its normal.
void body(vec4 on, float figure, float a, float b, float t, inout vec3 v, inout vec3 n) {
	int ra = int(figure * POSES + a + 0.5);
	int rb = int(figure * POSES + b + 0.5);
	mat4 m = bone(int(on.x), ra) * on.z + bone(int(on.y), ra) * (1.0 - on.z);
	if (t > 0.0) {
		mat4 o = bone(int(on.x), rb) * on.z + bone(int(on.y), rb) * (1.0 - on.z);
		m = m * (1.0 - t) + o * t;
	}
	v = (m * vec4(v, 1.0)).xyz;
	n = mat3(m) * n;
}

void stand(mat4 model, vec4 on, vec4 it, float wide, inout vec3 v, inout vec3 n) {
	float size = model[1].y * mix(1.0, larger, 0.6);
	body(on, it.x, model[1].x, model[1].z, model[0].y, v, n);
	mat3 turn = mat3(vec3(model[0].x, 0.0, model[0].z), vec3(0.0, model[1].y, 0.0), vec3(model[2].x, 0.0, model[2].z)) / model[1].y;
	v.xz *= wide;
	v = turn * (v * size) + model[3].xyz;
	n = turn * n;
}
