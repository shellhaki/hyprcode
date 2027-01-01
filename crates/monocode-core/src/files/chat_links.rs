//! Fresh lookup for a clicked transcript link, independent of the quick-open index.
use super::{document::resolve_path, index, remote};
use crate::scm::path_to_js;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

fn drive(path: &str) -> bool {
    path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && path.get(1..3) == Some(":/")
}

fn absolute(path: &str) -> bool {
    path.starts_with(['/', '~']) || drive(path) || remote::is_remote(Path::new(path))
}

fn full_path(base: &str, path: &str) -> String {
    if drive(path) && !remote::is_remote(Path::new(base)) {
        return path.into();
    }
    if drive(base) && !absolute(path) {
        return super::join_path(base, path);
    }
    path_to_js(&resolve_path(Path::new(path), Path::new(base)))
}

fn matches(path: &str, suffix: &str) -> bool {
    path.to_lowercase()
        .strip_suffix(suffix)
        .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('/'))
}

fn walk(
    root: &Path,
    suffix: &str,
    cancel: &AtomicBool,
    deadline: Instant,
    mut budget: usize,
) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    if !index::is_indexable_root(root) {
        return Ok(found);
    }
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        if Instant::now() >= deadline {
            return Err("File search timed out. Try a longer path.".into());
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return Ok(Vec::new());
            }
            if budget == 0 || Instant::now() >= deadline {
                return Err("File search limit reached. Try the full path.".into());
            }
            budget -= 1;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if !index::skip_walk_dir_name(&entry.file_name().to_string_lossy())
                    && !index::is_private_dir(&path)
                {
                    dirs.push(path);
                }
            } else if kind.is_file()
                && path
                    .strip_prefix(root)
                    .is_ok_and(|rel| matches(&path_to_js(rel), suffix))
            {
                found.push(path_to_js(&path));
            }
        }
    }
    found.sort();
    Ok(found)
}

fn remote_files(
    paths: &[String],
    cancel: &AtomicBool,
    first: bool,
    stat: impl Fn(&[String]) -> Result<Vec<serde_json::Value>, String>,
) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    // The host accepts up to 64 paths per stat request.
    for chunk in paths.chunks(64) {
        if cancel.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let stats = stat(chunk)?;
        for (path, stat) in chunk.iter().zip(stats) {
            if stat["mtimeMs"].is_number() {
                found.push(path.clone());
                if first {
                    return Ok(found);
                }
            }
        }
    }
    Ok(found)
}

/// Recent paths are in reverse chronological order. Only project matches need a picker.
pub fn chat_file_matches(
    base: &str,
    name: &str,
    recent: impl FnOnce() -> Vec<String>,
    cancel: &AtomicBool,
) -> Result<Vec<String>, String> {
    if name.is_empty() || cancel.load(Ordering::Relaxed) {
        return Ok(Vec::new());
    }
    let name = name.replace('\\', "/");
    let name = name.strip_prefix('/').filter(|s| drive(s)).unwrap_or(&name);
    let remote = remote::is_remote(Path::new(base));
    let stat = |paths: &[String]| remote::command("stat_files", serde_json::json!({"paths":paths}));
    let first = |paths: Vec<String>| {
        if remote {
            return remote_files(&paths, cancel, true, stat);
        }
        Ok(paths
            .into_iter()
            .take_while(|_| !cancel.load(Ordering::Relaxed))
            .find(|path| Path::new(path).is_file())
            .into_iter()
            .collect())
    };
    let mut direct = vec![full_path(base, name)];
    let mut suffix = name.trim_start_matches("./");
    if let Some((_, rest)) = suffix
        .split_once('/')
        .filter(|(first, _)| first.to_lowercase() == super::leaf_name(base).to_lowercase())
    {
        direct.push(full_path(base, rest));
        suffix = rest;
    }
    let found = first(direct)?;
    if !found.is_empty() || absolute(name) || suffix.is_empty() {
        return Ok(found);
    }
    let suffix = suffix.to_lowercase();
    let candidates = recent()
        .into_iter()
        .map(|path| full_path(base, &path.replace('\\', "/")))
        .filter(|path| matches(path, &suffix))
        .collect();
    let found = first(candidates)?;
    if !found.is_empty() || cancel.load(Ordering::Relaxed) {
        return Ok(found);
    }
    if remote {
        let files = super::list_project_files_sync_cancellable(base, Some(cancel))?;
        let paths: Vec<_> = files
            .into_iter()
            .filter(|file| {
                matches(&file.relative, &suffix)
                    && !file.relative.split('/').any(index::skip_walk_dir_name)
                    && super::is_equal_or_inside(&file.path, base)
            })
            .map(|file| file.path)
            .collect();
        return remote_files(&paths, cancel, false, stat);
    }
    walk(
        Path::new(base),
        &suffix,
        cancel,
        Instant::now() + Duration::from_secs(2),
        100_000,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn create(root: &Path, relative: &str) -> String {
        let file = root.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, []).unwrap();
        path_to_js(&file)
    }

    fn find(root: &Path, name: &str, recent: &[&str]) -> Vec<String> {
        chat_file_matches(
            root.to_str().unwrap(),
            name,
            || recent.iter().map(|s| s.to_string()).collect(),
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    #[test]
    fn fresh_worktree_search_includes_hidden_ignored_files_and_requires_whole_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("worktree");
        create(tmp.path(), "main/app-confirm-390.png");
        create(&root, "other/screens/not-app-confirm-390.png");
        fs::write(root.join(".gitignore"), ".hstack/\n").unwrap();
        let name = "app-confirm-390.png";
        assert!(find(&root, name, &[]).is_empty());
        let image = create(&root, ".hstack/ui/screens/app-confirm-390.png");
        assert_eq!(find(&root, name, &[]), [image.as_str()]);
        assert_eq!(
            find(&root, r".\SCREENS\APP-CONFIRM-390.PNG", &[]),
            [image.as_str()]
        );
        let other = create(&root, "test/myscreens/app-confirm-390.png");
        assert_eq!(
            find(&root, "./screens/app-confirm-390.png", &[&other]),
            [image.as_str()]
        );
        assert_eq!(find(&root, name, &[]), [image, other]);
    }

    #[test]
    fn direct_then_newest_existing_history_then_project() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("checkout");
        let older = create(&root, "a/data.bin");
        let newer = create(&root, "b/data.bin");
        let recent = ["gone/data.bin", "b/data.bin", &older];
        assert_eq!(find(&root, "data.bin", &recent), [newer]);
        assert_eq!(
            find(&root, "checkout/a/data.bin", &recent),
            [older.as_str()]
        );
        let direct = create(&root, "data.bin");
        assert_eq!(find(&root, "data.bin", &recent), [direct]);
        let outside = create(tmp.path(), "data.bin");
        assert_eq!(find(&root, &outside, &recent), [outside.as_str()]);
        fs::remove_file(&outside).unwrap();
        assert!(find(&root, &outside, &recent).is_empty());
        assert!(find(&root, "a", &[]).is_empty());
        assert!(find(&root, "", &[]).is_empty());
    }

    #[test]
    fn skips_build_trees_and_links_and_never_returns_a_partial_walk() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        for dir in [".git", "node_modules", "target", "vendor", "dist"] {
            create(&root, &format!("{dir}/Makefile"));
        }
        #[cfg(unix)]
        {
            let outside = create(tmp.path(), "outside/Makefile");
            std::os::unix::fs::symlink(tmp.path().join("outside"), root.join("link")).unwrap();
            fs::create_dir(root.join("src")).unwrap();
            std::os::unix::fs::symlink(outside, root.join("src/Makefile")).unwrap();
        }
        assert!(find(&root, "Makefile", &[]).is_empty());
        let cancel = AtomicBool::new(false);
        assert!(walk(&root, "makefile", &cancel, Instant::now(), 100).is_err());
        assert!(walk(
            &root,
            "makefile",
            &cancel,
            Instant::now() + Duration::from_secs(1),
            1
        )
        .is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(walk(&root, "makefile", &cancel, Instant::now(), 0)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn remote_stats_skip_missing_files_and_keep_recent_order_or_all_choices() {
        let paths: Vec<_> = ["gone", "new", "old"]
            .map(|dir| format!("remote://dev/repo/{dir}/a.rs"))
            .into();
        let stat = |_: &[String]| {
            Ok(vec![
                serde_json::json!({"mtimeMs":null}),
                serde_json::json!({"mtimeMs":0}),
                serde_json::json!({"mtimeMs":12}),
            ])
        };
        let cancel = AtomicBool::default();
        assert_eq!(
            remote_files(&paths, &cancel, true, stat).unwrap(),
            paths[1..2]
        );
        assert_eq!(
            remote_files(&paths, &cancel, false, stat).unwrap(),
            paths[1..]
        );
        cancel.store(true, Ordering::Relaxed);
        assert!(remote_files(&paths, &cancel, true, |_| panic!())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn windows_and_remote_paths_keep_their_roots() {
        assert_eq!(full_path("C:/repo", "src/x.rs"), "C:/repo/src/x.rs");
        assert_eq!(full_path("/repo", "D:/src/x.rs"), "D:/src/x.rs");
        assert_eq!(
            full_path("remote://dev/repo", "screens/x.png"),
            "remote://dev/repo/screens/x.png"
        );
        assert!(absolute("C:/src/file"));
        assert!(absolute("//server/share/file"));
        assert!(matches("C:/repo/SRC/a.RS", "src/a.rs"));
    }
}
