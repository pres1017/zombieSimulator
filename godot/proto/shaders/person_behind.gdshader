shader_type spatial;
render_mode unshaded, cull_back, depth_test_inverted, depth_draw_never;
// Whoever something stands before: faint, so that nobody is lost behind a house, and those made out brightly.
#define HIDDEN
#include "res://proto/shaders/person_body.gdshaderinc"
