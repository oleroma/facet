//! A second start on Windows finds every shader that the first one made. Says how long both took.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::process::Command;

    const SHADERS: &str = "FACET_TEST_SHADERS";
    if let Some(path) = std::env::var_os(SHADERS) {
        return start(path.into());
    }
    let folder = std::env::temp_dir().join(format!("facet-start-{}", std::process::id()));
    let exe = std::env::current_exe().expect("this test has a file");
    let run = || {
        let out = Command::new(&exe).env(SHADERS, folder.join("shaders.bin")).output().expect("this test starts again");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let (first, second) = (run(), run());
    println!("first start: {first}\nsecond start: {second}");
    std::fs::remove_dir_all(&folder).expect("the folder can be removed");
    assert!(!first.starts_with("0 shaders"), "the first start makes the shaders");
    assert!(second.starts_with("0 shaders"), "the second start makes none");
}

#[cfg(windows)]
fn start(path: std::path::PathBuf) {
    use facet_view::gpu::{Kit, keep_shaders, save_shaders};
    use rune::render::Gpu;
    use std::time::Instant;

    let began = Instant::now();
    keep_shaders(path, "1");
    rune::gpu::register_wgsl_compiler();
    let gpu = Gpu::try_with_features(Gpu::instance(), None, Default::default()).expect("Windows can draw");
    let card = began.elapsed();
    Kit::new(&gpu.device, 4, None).blit(&gpu.device, rune_gpu::TextureFormat::Bgra8Unorm);
    let all = began.elapsed();
    println!("{} shaders made, graphics card {card:?}, shaders {:?}", save_shaders(), all - card);
}
