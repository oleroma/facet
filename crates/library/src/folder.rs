//! The models in a folder that is in no repository.

use crate::*;
use std::collections::VecDeque;

/// Looks at no more files and folders than this, because the folder may be a whole disk.
const MOST: usize = 20_000;

/// Every model below `folder`, those near the top first when there are too many. Hidden folders and those of packages are left out.
pub fn models(folder: &Path) -> Res<RepoModels> {
    list(folder, MOST)
}

fn list(folder: &Path, most: usize) -> Res<RepoModels> {
    // A phone keeps copies that other apps handed over in a folder of its own, where they have nothing to do with each other.
    if cfg!(target_os = "android") && !folder.starts_with("/storage") {
        return Err("Android does not show what is around this file".into());
    }
    let mut wait = VecDeque::from([(folder.to_path_buf(), String::new())]);
    let (mut paths, mut seen) = (vec![], 0);
    while let Some((dir, prefix)) = wait.pop_front() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(l) => l,
            Err(e) if prefix.is_empty() => return Err(format!("This folder could not be read: {e}")),
            Err(_) => continue,
        };
        for e in entries.filter_map(Result::ok) {
            seen += 1;
            // Links are not followed, since they may lead in circles.
            let (Ok(name), Ok(kind)) = (e.file_name().into_string(), e.file_type()) else { continue };
            let path = format!("{prefix}{name}");
            if kind.is_dir() && !name.starts_with('.') && name != "node_modules" {
                wait.push_back((e.path(), path + "/"));
            } else if !kind.is_dir() && is_model(&name) {
                paths.push(path);
            }
        }
        if seen >= most {
            break;
        }
    }
    let cut = !wait.is_empty();
    paths.sort();
    Ok(RepoModels { root: folder.to_string_lossy().into_owned(), paths, cut, head: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_models_below_a_folder_and_stops_in_time() {
        let dir = tempfile::tempdir().unwrap();
        for p in ["top.stl", "a/b/deep.OBJ", "a/notes.txt", ".git/no.stl", "node_modules/no.stl"] {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let all = models(dir.path()).unwrap();
        assert_eq!((all.paths, all.cut), (vec!["a/b/deep.OBJ".to_string(), "top.stl".into()], false));
        let few = list(dir.path(), 1).unwrap();
        assert_eq!((few.paths, few.cut), (vec!["top.stl".to_string()], true));
        assert!(models(&dir.path().join("gone")).is_err());
    }
}
