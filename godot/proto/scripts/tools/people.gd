extends SceneTree
## Makes Godot's own files of what art/people_pack.py left: a mesh for each figure and one picture that holds
## every pose of all of them, three texels a bone, a row a pose. See art/people.sh.

func _init() -> void:
	var all: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(OS.get_cmdline_user_args()[0]))
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path("res://proto/people"))
	var rows := PackedFloat32Array()
	for f: Dictionary in all.figures:
		var a := []
		a.resize(Mesh.ARRAY_MAX)
		a[Mesh.ARRAY_VERTEX] = _v3(f.v)
		a[Mesh.ARRAY_NORMAL] = _v3(f.n)
		var uv := PackedVector2Array()
		for k in range(0, f.uv.size(), 2):
			uv.append(Vector2(f.uv[k], f.uv[k + 1]))
		a[Mesh.ARRAY_TEX_UV] = uv
		a[Mesh.ARRAY_CUSTOM0] = PackedFloat32Array(f.bones)
		a[Mesh.ARRAY_INDEX] = PackedInt32Array(f.tri)
		var m := ArrayMesh.new()
		m.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, a, [], {}, Mesh.ARRAY_CUSTOM_RGBA_FLOAT << Mesh.ARRAY_FORMAT_CUSTOM0_SHIFT)
		ResourceSaver.save(m, "res://proto/people/%s.res" % f.name, ResourceSaver.FLAG_COMPRESS)
		rows.append_array(PackedFloat32Array(f.poses))
	var img := Image.create_from_data(int(all.bones) * 3, int(all.poses) * all.figures.size(), false, Image.FORMAT_RGBAF, rows.to_byte_array())
	img.convert(Image.FORMAT_RGBAH)
	ResourceSaver.save(img, "res://proto/people/poses.res", ResourceSaver.FLAG_COMPRESS)
	print("PEOPLE ", all.figures.size(), " figures, poses ", img.get_size())
	quit()


func _v3(l: Array) -> PackedVector3Array:
	var out := PackedVector3Array()
	for k in range(0, l.size(), 3):
		out.append(Vector3(l[k], l[k + 1], l[k + 2]))
	return out
