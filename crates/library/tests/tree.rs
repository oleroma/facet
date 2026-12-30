//! Folders and names of models.

use facet_library::tree::*;

fn l(p: &[&str]) -> Vec<String> {
    p.iter().map(|s| s.to_string()).collect()
}
fn names(f: &[Folder]) -> Vec<(&str, &str)> {
    f.iter().map(|f| (f.name.as_str(), f.path.as_str())).collect()
}

#[test]
fn sorts_folders_and_models_by_name_with_numbers_in_counting_order() {
    let t = folder_tree(&l(&["b/part10.stl", "b/part2.stl", "a/x.obj", "top.glb", "Base.stl"]));
    assert_eq!(t.models, ["Base.stl", "top.glb"]);
    assert_eq!(names(&t.folders), [("a", "a"), ("b", "b")]);
    assert_eq!(t.folders[1].models, ["b/part2.stl", "b/part10.stl"]);
}
#[test]
fn puts_a_folder_that_only_holds_one_folder_on_the_same_row_as_it() {
    let t = folder_tree(&l(&["hw/case/left/a.stl", "hw/case/right/b.stl", "one/two/c.stl", "one/d.stl"]));
    assert_eq!(names(&t.folders), [("hw/case", "hw/case"), ("one", "one")]);
    assert_eq!(names(&t.folders[0].folders), [("left", "hw/case/left"), ("right", "hw/case/right")]);
    assert_eq!(t.folders[1].folders[0].models, ["one/two/c.stl"]);
    assert_eq!(folder_tree(&[]), Folder::default());
}
#[test]
fn knows_what_is_inside_a_folder() {
    assert!(holds_path("hw/case", "hw/case/left/a.stl") && !holds_path("hw/case", "hw/case-old/a.stl"));
}
#[test]
fn addresses_models_on_windows_on_android_and_on_github() {
    assert_eq!(address_in("D:\\dev\\grip", "hw/a b.stl"), "D:\\dev\\grip\\hw\\a b.stl");
    assert_eq!(address_in("D:\\", "a.stl"), "D:\\a.stl");
    assert_eq!(address_in("/storage/emulated/0/grip", "hw/a.stl"), "/storage/emulated/0/grip/hw/a.stl");
    assert_eq!(address_in("github://olex/grip/feature%2Fx", "hw/a.stl"), "github://olex/grip/feature%2Fx/hw/a.stl");
    assert_eq!(["D:\\dev\\grip", "/storage/grip", "github://olex/grip/main"].map(repo_name), ["grip"; 3]);
}
#[test]
fn finds_models_by_words_of_their_file_and_folder_names() {
    let paths = l(&["hw/Case/left.stl", "hw/case/right.stl", "hw/lid.obj"]);
    assert_eq!(find_models(&paths, "case"), paths[..2]);
    assert_eq!(find_models(&paths, "RIGHT hw"), paths[1..2]);
    assert_eq!(find_models(&paths, "case\\ri"), paths[1..2]);
    assert_eq!(find_models(&paths, ".obj"), paths[2..]);
    assert!(find_models(&paths, "case lid").is_empty());
}
#[test]
fn lists_models_in_the_order_they_are_shown_folders_first() {
    assert_eq!(models_in(&folder_tree(&l(&["top.stl", "b/2.stl", "a/c/1.stl", "a/z.stl"]))), ["a/c/1.stl", "a/z.stl", "b/2.stl", "top.stl"]);
}
#[test]
fn finds_the_open_model_in_a_zip_by_its_name_then_by_its_folders() {
    let sure = |paths: &[&str], p: &str| match_in(&l(paths), p).sure;
    assert_eq!(sure(&["stl/Bracket.STL", "stl/lid.stl"], "hw/bracket.stl").as_deref(), Some("stl/Bracket.STL"));
    assert_eq!(sure(&["out/left/a.stl", "out/right/a.stl"], "hw/right/a.stl").as_deref(), Some("out/right/a.stl"));
    assert_eq!(match_in(&l(&["x/a.stl", "y/a.stl", "b.stl"]), "hw/a.stl"), Match { sure: None, close: l(&["x/a.stl", "y/a.stl"]) });
    assert_eq!(match_in(&l(&["bracket.obj", "bracket-v1.stl", "lid.stl"]), "bracket-v2.stl"), Match { sure: None, close: l(&["bracket-v1.stl", "bracket.obj"]) });
    assert_eq!(match_in(&l(&["lid.stl"]), "bracket.stl"), Match { sure: None, close: vec![] });
}
