//! Keeps compiled shaders between starts. Windows compiles the shaders of a program anew in every start, which takes
//! seconds, unless the program keeps the result itself. Other systems have a cache for it.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

type Key = [u8; 32];

/// Compiled shaders in one file, which starts with a checksum of the rest and the version of the Facet that made it.
/// Another version makes them anew, because Rune may have changed how it translates them.
struct Shelf {
    path: PathBuf,
    version: String,
    /// The shaders, and how many of them are not in the file.
    kept: Mutex<(HashMap<Key, Vec<u8>>, usize)>,
}

fn take<'a>(from: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (part, rest) = from.split_at_checked(n)?;
    *from = rest;
    Some(part)
}
fn take_long<'a>(from: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32::from_le_bytes(take(from, 4)?.try_into().ok()?);
    take(from, n as usize)
}
fn put_long(to: &mut Vec<u8>, part: &[u8]) {
    to.extend((part.len() as u32).to_le_bytes());
    to.extend(part);
}

fn unpack(file: &[u8], version: &str) -> Option<HashMap<Key, Vec<u8>>> {
    let (sum, mut rest) = file.split_first_chunk::<32>()?;
    if Sha256::digest(rest)[..] != sum[..] || take_long(&mut rest)? != version.as_bytes() {
        return None;
    }
    let mut out = HashMap::new();
    while !rest.is_empty() {
        out.insert(take(&mut rest, 32)?.try_into().ok()?, take_long(&mut rest)?.to_vec());
    }
    Some(out)
}
fn pack(shaders: &HashMap<Key, Vec<u8>>, version: &str) -> Vec<u8> {
    let mut rest = vec![];
    put_long(&mut rest, version.as_bytes());
    for (key, code) in shaders {
        rest.extend(key);
        put_long(&mut rest, code);
    }
    [&Sha256::digest(&rest)[..], &rest].concat()
}

impl Shelf {
    fn open(path: PathBuf, version: &str) -> Shelf {
        let kept = std::fs::read(&path).ok().and_then(|f| unpack(&f, version)).unwrap_or_default();
        Shelf { path, version: version.into(), kept: Mutex::new((kept, 0)) }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    fn get(&self, key: Key, make: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
        if let Some(code) = self.kept.lock().unwrap().0.get(&key) {
            return Ok(code.clone());
        }
        // Not locked meanwhile, because several threads make shaders at the same time.
        let code = make()?;
        let mut kept = self.kept.lock().unwrap();
        kept.0.insert(key, code.clone());
        kept.1 += 1;
        Ok(code)
    }
    fn save(&self) -> std::io::Result<usize> {
        let mut kept = self.kept.lock().unwrap();
        if kept.1 == 0 {
            return Ok(0);
        }
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // The finished file takes the place of the old one, so no other Facet reads half of it.
        let fresh = self.path.with_extension(std::process::id().to_string());
        std::fs::write(&fresh, pack(&kept.0, &self.version))?;
        std::fs::rename(&fresh, &self.path)?;
        Ok(std::mem::take(&mut kept.1))
    }
}

static SHELF: OnceLock<Shelf> = OnceLock::new();

/// Uses the shaders in this file from now on. Call it before anything is drawn.
pub fn keep_shaders(path: PathBuf, version: &str) {
    if SHELF.set(Shelf::open(path, version)).is_ok() {
        #[cfg(windows)]
        windows::register();
    }
}

/// Writes the shaders that were not in the file yet, and says how many.
pub fn save_shaders() -> usize {
    let Some(shelf) = SHELF.get() else { return 0 };
    shelf.save().unwrap_or_else(|e| {
        eprintln!("The compiled shaders could not be kept: {e}");
        0
    })
}

#[cfg(windows)]
mod windows {
    use super::{Digest, Key, SHELF, Sha256, put_long};
    use rune_gpu::dx12::shader::compile_hlsl_fxc;
    use rune_gpu::dx12::{Dx12WgslCompilerHooks, RootSignatureBindings, ShaderStageKind, register_wgsl_compiler};
    use rune_gpu::wgsl_hooks::{self, HlslEmitRequest};

    pub fn register() {
        register_wgsl_compiler(Dx12WgslCompilerHooks { compile });
    }

    type Pair<'a> = Option<(&'a str, &'a str)>;

    /// Compiles a shader the way Rune does, unless it was compiled before.
    fn compile(source: &str, entry: &str, stage: ShaderStageKind, b: &RootSignatureBindings, constants: &[(&str, f64)], vertex: Pair) -> Result<Vec<u8>, String> {
        // Everything that the result depends on.
        let mut all = vec![];
        put_long(&mut all, source.as_bytes());
        put_long(&mut all, format!("{entry} {stage:?} {b:?} {constants:?} {vertex:?}").as_bytes());
        let key: Key = Sha256::digest(&all).into();
        let make = || {
            let request = HlslEmitRequest {
                source,
                entry_point: Some(entry),
                resource_map: &b.resource_map,
                sampler_index_buffers: &b.sampler_index_buffers,
                immediates_register: b.immediates.map(|(space, register, _)| (space, register)),
                special_constants_register: b.special_constants,
                constants,
                paired_vertex: vertex,
            };
            let hooks = wgsl_hooks::get().ok_or("Nothing here translates shaders")?;
            let hlsl = (hooks.emit_hlsl)(&request)?;
            let profile = match stage {
                ShaderStageKind::Vertex => "vs_5_1",
                ShaderStageKind::Fragment => "ps_5_1",
                ShaderStageKind::Compute => "cs_5_1",
            };
            compile_hlsl_fxc(&hlsl.source, entry, profile).map_err(|e| e.to_string())
        };
        SHELF.get().ok_or("The shaders are not kept")?.get(key, make)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_are_made_once_for_each_version() {
        let folder = std::env::temp_dir().join(format!("facet-shaders-{}", std::process::id()));
        let path = folder.join("shaders.bin");
        let never = || Err("made again".to_string());
        let (a, b) = ([1; 32], [2; 32]);

        let shelf = Shelf::open(path.clone(), "1");
        assert_eq!(shelf.get(a, || Ok(vec![7; 100])), Ok(vec![7; 100]));
        assert_eq!(shelf.get(b, || Ok(vec![])), Ok(vec![]));
        shelf.save().unwrap();

        let again = Shelf::open(path.clone(), "1");
        assert_eq!(again.get(a, never), Ok(vec![7; 100]));
        assert_eq!(again.get(b, never), Ok(vec![]));
        assert!(Shelf::open(path.clone(), "2").get(a, never).is_err());

        // A damaged file counts as none.
        let mut file = std::fs::read(&path).unwrap();
        *file.last_mut().unwrap() ^= 1;
        std::fs::write(&path, file).unwrap();
        assert!(Shelf::open(path, "1").get(a, never).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
