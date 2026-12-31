// A window in walls, roofs and crowns before whoever is followed: thinned out by a pattern that keeps
// still on the screen, soft at its edge, so nothing flickers as they or the camera move.
uniform vec4 peep = vec4(0.0); // where they stand (x, z), how wide it is (m), how open (0 to 1)
// what is nearer to the eye than this (m) is not in its way
uniform float too_near = 0.0;

// how much of what is drawn at a place is to be left, from 0 to 1
float unveiled(vec3 at, mat4 view, bool deep) {
	vec3 p = (view * vec4(at, 1.0)).xyz;
	float left = too_near > 0.0 ? smoothstep(too_near * 0.75, too_near * 1.25, -p.z) : 1.0;
	if (peep.w <= 0.0 || at.y < 0.35) {
		return at.y < 0.35 ? 1.0 : left;
	}
	// (as seen on the screen, from their waist)
	vec3 q = (view * vec4(peep.x, 0.9, peep.y, 1.0)).xyz;
	vec2 on = p.xy * (deep ? q.z / min(p.z, -0.1) : 1.0) - q.xy;
	float inside = 1.0 - smoothstep(0.55, 1.0, length(on) / peep.z);
	return min(left, 1.0 - 0.88 * inside * peep.w * smoothstep(0.3, 1.0, p.z - q.z));
}
