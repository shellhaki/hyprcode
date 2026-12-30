//! Where HyprCode keeps its own data. MonoCode's folders are never opened.
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

const DATABASE: &str = "hyprcode.db";
static OPENED: OnceLock<PathBuf> = OnceLock::new();

/// The database of an installed release build.
pub fn release_database() -> PathBuf {
    base().join("HyprCode").join(DATABASE)
}

/// The database of a development build. `MONOCODE_NATIVE_DATA_DIR` moves it.
pub fn dev_database() -> PathBuf {
    std::env::var_os("MONOCODE_NATIVE_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| base().join("HyprCode Development"))
        .join(DATABASE)
}

/// Remembers which database this run uses, so every other file goes beside it.
pub fn set_opened(database: &Path) {
    let directory = database.parent().unwrap_or(Path::new("."));
    let _ = OPENED.set(directory.to_path_buf());
}

/// The folder of the database in use, for sounds, pictures and other files.
pub fn directory() -> PathBuf {
    OPENED.get().cloned().unwrap_or_else(|| {
        dev_database()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    })
}

/// Fails when `path` is in one of MonoCode's data folders, also through a link.
pub fn refuse_monocode(path: &Path) -> Result<(), String> {
    if in_monocode_folder(path) || in_monocode_folder(&resolve(path)) {
        return Err(format!(
            "{} belongs to MonoCode. HyprCode only opens its own data.",
            path.display()
        ));
    }
    Ok(())
}

fn in_monocode_folder(path: &Path) -> bool {
    path.components().any(|part| {
        let name = part.as_os_str().to_string_lossy().to_lowercase();
        name.starts_with("com.monocode.") || name == "monocode development"
    })
}

/// Follows links, including in a path whose last parts do not exist yet.
fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    // A link to a file that does not exist yet cannot be canonicalized.
    if let Ok(target) = std::fs::read_link(path) {
        return path.parent().unwrap_or(Path::new("")).join(target);
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => resolve(parent).join(name),
        _ => path.to_path_buf(),
    }
}

fn base() -> PathBuf {
    let home = || crate::accounts::home().unwrap_or_default();
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join("AppData/Local"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{monocode_database, Store};

    #[test]
    fn release_and_development_use_two_hyprcode_folders() {
        let release = release_database();
        assert!(release.ends_with("HyprCode/hyprcode.db"));
        if std::env::var_os("MONOCODE_NATIVE_DATA_DIR").is_none() {
            let dev = dev_database();
            assert!(dev.ends_with("HyprCode Development/hyprcode.db"));
            refuse_monocode(&dev).unwrap();
        }
        refuse_monocode(&release).unwrap();
    }

    #[test]
    fn monocode_folders_are_refused_and_similar_names_are_not() {
        assert!(refuse_monocode(&monocode_database()).is_err());
        for path in [
            "/data/com.monocode.desktop/monocode.db",
            "/data/COM.Monocode.Desktop/new.db",
            "/data/Monocode Development/monocode.db",
        ] {
            assert!(refuse_monocode(Path::new(path)).is_err(), "{path}");
        }
        for path in ["/code/monocode/lab.db", "/data/HyprCode/hyprcode.db"] {
            refuse_monocode(Path::new(path)).unwrap();
        }
    }

    #[test]
    fn the_store_never_creates_or_reads_files_in_a_monocode_folder() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("com.monocode.desktop");
        std::fs::create_dir(&folder).unwrap();
        let database = folder.join("monocode.db");
        std::fs::write(&database, "their data").unwrap();

        for path in [&database, &folder.join("new/hyprcode.db")] {
            assert!(Store::open_monocode(path).is_err());
            assert!(Store::read_monocode(path).is_err());
            assert!(Store::open(path).is_err());
        }
        assert_eq!(std::fs::read(&database).unwrap(), b"their data");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn links_into_a_monocode_folder_are_refused() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("com.monocode.desktop");
        std::fs::create_dir(&folder).unwrap();
        let folder_link = root.path().join("HyprCode");
        symlink(&folder, &folder_link).unwrap();
        let file_link = root.path().join("hyprcode.db");
        symlink(folder.join("monocode.db"), &file_link).unwrap();

        for path in [folder_link.join("hyprcode.db"), file_link] {
            assert!(Store::open_monocode(&path).is_err(), "{}", path.display());
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    }
}
