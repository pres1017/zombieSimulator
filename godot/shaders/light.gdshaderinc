// What the time of day does to a color. `night`: 0 by day, 1 in the dark; `dusk`: 1 at sunrise and
// sunset.
uniform float night = 0.0;
uniform float dusk = 0.0;

vec3 daylight(vec3 c, float keep) {
	vec3 dark = c * vec3(0.30, 0.35, 0.52);
	c = mix(c, c * vec3(1.10, 0.90, 0.74), dusk * 0.6);
	return mix(c, mix(dark, c, keep), night);
}
