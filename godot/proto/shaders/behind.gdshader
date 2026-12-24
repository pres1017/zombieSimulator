shader_type spatial;
render_mode unshaded, cull_disabled, depth_test_inverted, depth_draw_never;
// Whoever something stands before: faint, so that nobody is lost behind a house.
#define HIDDEN
#include "res://proto/shaders/figure.gdshaderinc"
