shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never, depth_test_inverted;
// The same where a wall, a roof or a tree is before them: all of them shines through.
#define HIDDEN
#include "res://proto/shaders/glow.gdshaderinc"
