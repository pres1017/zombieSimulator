// A window in walls, roofs and crowns before whoever is followed: thinned out by a pattern that keeps
// still on the screen, soft at its edge, so nothing flickers as they or the camera move.
uniform vec4 peep = vec4(0.0); // where they stand (x, z), how wide it is (m), how open (0 to 1)
uniform vec2 behind = vec2(0.0, -1.0); // away from the camera along the ground
uniform vec2 slope = vec2(0.0, 1.0); // cosine and sine of how steeply it looks down

// how much of what is drawn at a place is to be left, from 0 to 1
float unveiled(vec3 at) {
	if (peep.w <= 0.0 || at.y < 0.35) {
		return 1.0;
	}
	// (as seen on the screen, from their waist)
	vec2 d = at.xz - peep.xy;
	float far = dot(d, behind);
	float v = far * slope.y + (at.y - 0.9) * slope.x;
	float u = dot(d, vec2(-behind.y, behind.x));
	float nearer = (at.y - 0.9) * slope.y - far * slope.x;
	float inside = 1.0 - smoothstep(0.55, 1.0, length(vec2(u, v)) / peep.z);
	return 1.0 - 0.88 * inside * peep.w * smoothstep(0.3, 1.0, nearer);
}
