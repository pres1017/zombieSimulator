// how much there must be of something to be seen at this pixel: so things fade without being glass
float grille(vec2 at) {
	ivec2 p = ivec2(at) & ivec2(3);
	int k = p.x ^ p.y;
	return (float(((k & 1) << 3) | ((p.y & 1) << 2) | (k & 2) | ((p.y & 2) >> 1)) + 0.5) / 16.0;
}
