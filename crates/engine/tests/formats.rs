//! Small files in the formats that carry more than triangles.

use facet_engine::load::Files;
use facet_engine::model::Model;
use facet_engine::scene::material_changes;

#[track_caller]
fn read(name: &str, b: &[u8]) -> Model {
    Model::read(name, b, &Files::new(&|_| None, false), None).unwrap()
}
fn problem(name: &str, b: &[u8]) -> String {
    Model::read(name, b, &Files::new(&|_| None, false), None).err().expect("it must not open")
}

const TRIANGLE: &str = "data:application/octet-stream;base64,AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAA";

fn gltf(node: &str, color: &str) -> String {
    format!(
        r##"{{"asset":{{"version":"2.0"}},"scenes":[{{"nodes":[0]}}],"nodes":[{node}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"material":0}}]}}],"materials":[{{"name":"skin","pbrMetallicRoughness":{{"baseColorFactor":[{color},1]}}}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],"bufferViews":[{{"buffer":0,"byteLength":36}}],
        "buffers":[{{"byteLength":36,"uri":"{TRIANGLE}"}}]}}"##
    )
}

#[test]
fn places_the_parts_of_a_gltf_file() {
    let m = read("a.gltf", gltf(r#"{"mesh":0,"translation":[5,0,0],"scale":[2,3,1]}"#, "1,0,0").as_bytes());
    assert_eq!((m.stats.min, m.stats.max), ([5., 0., 0.], [7., 3., 0.]));
}

#[test]
fn keeps_the_outside_of_mirrored_parts_on_the_outside() {
    let m = read("a.gltf", gltf(r#"{"mesh":0,"scale":[-1,1,1]}"#, "1,0,0").as_bytes());
    assert_eq!(m.topo.normal(0), [0., 0., 1.]);
}

#[test]
fn names_what_changed_about_a_material() {
    let [a, b] = ["1,0,0", "0,0,1"].map(|c| read("a.gltf", gltf(r#"{"mesh":0}"#, c).as_bytes()).materials);
    let c = material_changes(&a, &b);
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].name.as_str(), c[0].what.as_str()), ("skin", "colour #ff0000 → #0000ff"));
    assert!(material_changes(&a, &a).is_empty());
    assert_eq!(material_changes(&a, &[])[0].what, "material removed");
}

const PLY: &str = "element vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\n\
    element face 1\nproperty list uchar int vertex_indices\nend_header\n";

#[test]
fn reads_ply_as_text_and_binary_with_colours() {
    let text = format!("ply\nformat ascii 1.0\n{PLY}0 0 0 255 0 0\n1 0 0 0 0 0\n1 1 0 0 0 0\n0 1 0 0 0 0\n4 0 1 2 3\n");
    let corners: [([f32; 3], [u8; 3]); 4] = [([0.; 3], [255, 0, 0]), ([1., 0., 0.], [0; 3]), ([1., 1., 0.], [0; 3]), ([0., 1., 0.], [0; 3])];
    let mut big = format!("ply\nformat binary_big_endian 1.0\n{PLY}").into_bytes();
    for (p, c) in corners {
        big.extend(p.iter().flat_map(|x| x.to_be_bytes()));
        big.extend(c);
    }
    big.push(4);
    big.extend([0i32, 1, 2, 3].iter().flat_map(|i| i.to_be_bytes()));
    for b in [text.as_bytes(), &big] {
        let m = read("a.ply", b);
        assert_eq!((m.stats.triangles, m.stats.area), (2, 1.));
        assert_eq!(m.scene.unwrap().color[0], [1., 0., 0., 1.]);
    }
}

#[test]
fn says_why_a_file_has_nothing_to_show() {
    let points = "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n";
    assert!(problem("a.ply", points.as_bytes()).contains("point cloud"));
    assert_eq!(problem("a.stl", b""), "This file is empty");
    assert_eq!(problem("a.glb", b"nothing like it, but long enough"), "This is not a valid GLB file");
    assert_eq!(problem("a.step", b"x"), "Facet cannot open .step files");
}

#[test]
fn finds_the_points_of_a_collada_mesh_and_stands_it_up() {
    let b = r##"<COLLADA><asset><unit meter="0.5"/><up_axis>Z_UP</up_axis></asset><library_geometries><geometry id="g"><mesh>
        <source id="p"><float_array count="9">0 0 0 2 0 0 0 0 4</float_array><technique_common><accessor count="3" stride="3"/></technique_common></source>
        <vertices id="v"><input semantic="POSITION" source="#p"/></vertices>
        <triangles count="1"><input semantic="VERTEX" source="#g/elsewhere" offset="0"/><p>0 1 2</p></triangles></mesh></geometry></library_geometries>
        <library_visual_scenes><visual_scene id="s"><node><instance_geometry url="#g"/></node></visual_scene></library_visual_scenes></COLLADA>"##;
    let m = read("a.dae", b.as_bytes());
    let max = m.stats.max;
    assert!((max[0] - 1.).abs() < 1e-6 && (max[1] - 2.).abs() < 1e-6 && max[2].abs() < 1e-6, "{max:?}");
}

#[test]
fn builds_the_shapes_of_a_vrml_file() {
    let b = b"#VRML V2.0 utf8\nDEF B Transform { translation 5 0 0 children [ Shape { appearance Appearance { material Material { diffuseColor 1 0 0 } } geometry Box { size 2 4 6 } } ] }\n\
        Transform { scale 1 1 2 children USE B } # done\n";
    let m = read("a.wrl", b);
    assert_eq!((m.stats.shells, m.stats.triangles), (2, 24));
    assert_eq!((m.stats.min, m.stats.max), ([4., -2., -6.], [6., 2., 6.]));
    assert!(m.stats.volume > 0. && m.materials[0].contains("#ff0000"));
}

#[test]
fn reads_amf_in_its_unit() {
    let p = |x, y, z| format!("<vertex><coordinates><x>{x}</x><y>{y}</y><z>{z}</z></coordinates></vertex>");
    let b = format!(
        "<amf unit=\"inch\"><object id=\"1\"><mesh><vertices>{}{}{}</vertices><volume><triangle><v1>0</v1><v2>1</v2><v3>2</v3></triangle></volume></mesh></object></amf>",
        p(0, 0, 0),
        p(1, 0, 0),
        p(0, 1, 0)
    );
    assert!((read("a.amf", b.as_bytes()).stats.max[0] - 25.4).abs() < 1e-4);
}
