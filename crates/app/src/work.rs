//! Reading models, and the few that are kept ready.

use facet_engine::load::Files;
use facet_engine::model::{FirstLook, Model};
use facet_library::{Library, Res, Revision, tree::name_of};
use std::sync::{Arc, Mutex, OnceLock};

/// Where a version comes from.
#[derive(Clone)]
#[expect(clippy::large_enum_variant, reason = "there are only ever a few of these")]
pub enum Source {
    /// A file by its address.
    File(String),
    Commit {
        root: String,
        revision: Revision,
    },
}

impl Source {
    pub fn read(&self, lib: &Library, early: Option<&dyn Fn(FirstLook)>) -> Res<(Model, String)> {
        match self {
            Source::File(address) => {
                let f = lib.read(address)?;
                let sibling = |rel: &str| lib.sibling(address, rel).ok();
                Ok((Model::read(name_of(address), &f.data, &Files::new(&sibling, false), early)?, f.id))
            }
            Source::Commit { root, revision: r } => {
                let data = lib.blob(root, &r.blob, false)?;
                let sibling = |rel: &str| lib.blob_sibling(root, &r.hash, &r.path, rel).ok();
                Ok((Model::read(name_of(&r.path), &data, &Files::new(&sibling, false), early)?, r.blob.clone()))
            }
        }
    }

    /// Reads a version for a small picture: without its images, and not if it is bigger than `limit`.
    pub fn preview(&self, lib: &Library, local: bool, limit: u64, too_large: &str) -> Res<Model> {
        let Source::Commit { root, revision: r } = self else { return self.read(lib, None).map(|m| m.0) };
        let data = lib.blob(root, &r.blob, local)?;
        if data.len() as u64 > limit {
            return Err(too_large.into());
        }
        let sibling = |rel: &str| lib.blob_sibling(root, &r.hash, &r.path, rel).ok();
        Model::read(name_of(&r.path), &data, &Files::new(&sibling, true), None).map_err(Into::into)
    }
}

type Slot = Arc<OnceLock<Res<Arc<Model>>>>;

/// A handful of versions, kept for flipping back and forth. The last used one is at the end.
#[derive(Default)]
pub struct Models(Mutex<Vec<(String, Slot)>>);

const KEPT: usize = 6;

impl Models {
    /// The model with this name, made by `make` unless it is here. Two that ask at the same time share one.
    pub fn get(&self, key: &str, make: impl FnOnce() -> Res<Arc<Model>>) -> Res<Arc<Model>> {
        let slot = {
            let mut list = self.0.lock().unwrap();
            let had = list.iter().position(|x| x.0 == key).map(|i| list.remove(i).1);
            let slot = had.unwrap_or_default();
            list.push((key.into(), slot.clone()));
            let extra = list.len().saturating_sub(KEPT);
            list.drain(..extra);
            slot
        };
        let result = slot.get_or_init(make).clone();
        if result.is_err() {
            self.forget(key);
        }
        result
    }
    pub fn forget(&self, key: &str) {
        self.0.lock().unwrap().retain(|x| x.0 != key);
    }
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}
