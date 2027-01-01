use super::{Download, Installation, Installed, PackageKind, Update};
use std::{
    fs,
    path::{Component, Path},
    process::Command,
};

pub(super) fn install(
    update: &Update,
    download: Download,
    installation: &Installation,
) -> Result<Installed, String> {
    match installation.kind {
        #[cfg(target_os = "macos")]
        PackageKind::App => install_mac(update, &download.path, &installation.path),
        #[cfg(target_os = "linux")]
        PackageKind::Appimage => install_appimage(&download.path, &installation.path),
        #[cfg(target_os = "linux")]
        PackageKind::Deb | PackageKind::Rpm => {
            let extension = installation.kind.suffix();
            let package = download
                ._directory
                .path()
                .join(format!("update.{extension}"));
            fs::rename(&download.path, &package).map_err(|e| e.to_string())?;
            let (command, argument) = if installation.kind == PackageKind::Deb {
                ("/usr/bin/dpkg", "-i")
            } else {
                ("/usr/bin/rpm", "-U")
            };
            success(
                Command::new("pkexec")
                    .arg(command)
                    .arg(argument)
                    .arg("--")
                    .arg(package),
                "The package update was cancelled or failed",
            )?;
            Ok(Installed::Relaunch(installation.path.clone()))
        }
        #[cfg(any(target_os = "linux", windows))]
        PackageKind::Binary => {
            let (name, header): (_, &[u8]) = if cfg!(windows) {
                ("HyprCode.exe", b"MZ")
            } else {
                ("hyprcode", b"\x7fELF")
            };
            install_binary(&download.path, &installation.path, name, header)
        }
        #[cfg(windows)]
        PackageKind::Nsis => {
            use std::os::windows::process::CommandExt;
            let installer = download._directory.path().join("update.exe");
            fs::rename(&download.path, &installer).map_err(|e| e.to_string())?;
            let directory = installation
                .path
                .parent()
                .ok_or("Cannot locate the installation")?;
            // NSIS requires /D to be last and unquoted, including paths with spaces.
            Command::new(&installer)
                .arg("/S")
                .arg(format!("/UPDATEPID={}", std::process::id()))
                .raw_arg(format!("/D={}", directory.display()))
                .spawn()
                .map_err(|e| e.to_string())?;
            // The installer waits for our normal quit hooks, replaces the app and
            // launches it. Keep its executable alive after the old app exits.
            let _ = download._directory.keep();
            Ok(Installed::InstallerStarted)
        }
        _ => {
            let _ = (update, download);
            Err("This installation cannot install native updates".into())
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn success(command: &mut Command, message: &str) -> Result<(), String> {
    let output = command.output().map_err(|e| format!("{message}: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{message}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Prepare first, then swap on the same filesystem, retaining the original if
/// the second rename fails. A failed rollback leaves its backup for recovery.
fn replace(prepared: &Path, target: &Path, backup: &Path) -> Result<(), String> {
    fs::rename(target, backup).map_err(|e| e.to_string())?;
    if let Err(error) = fs::rename(prepared, target) {
        return match fs::rename(backup, target) {
            Ok(()) => Err(format!(
                "Could not install update; the previous version was restored: {error}"
            )),
            Err(rollback) => Err(format!(
                "Could not install update: {error}. The previous version is at {}: {rollback}",
                backup.display()
            )),
        };
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_appimage(package: &Path, target: &Path) -> Result<Installed, String> {
    use std::io::Read;
    let mut header = [0u8; 11];
    fs::File::open(package)
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(|e| e.to_string())?;
    if &header[..4] != b"\x7fELF" || &header[8..11] != b"AI\x02" {
        return Err("The update is not a type-2 AppImage".into());
    }
    let parent = target
        .parent()
        .ok_or("Cannot locate the AppImage directory")?;
    let stage = tempfile::Builder::new()
        .prefix(".monocode-update-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let prepared = stage.path().join("new.AppImage");
    fs::copy(package, &prepared).map_err(|e| e.to_string())?;
    fs::set_permissions(
        &prepared,
        fs::metadata(target)
            .map_err(|e| e.to_string())?
            .permissions(),
    )
    .map_err(|e| e.to_string())?;
    let backup = stage.path().join("previous.AppImage");
    let result = replace(&prepared, target, &backup);
    if result.is_err() && backup.exists() {
        let _ = stage.keep();
    }
    result?;
    Ok(Installed::Relaunch(target.to_path_buf()))
}

fn visit_archive(
    package: &Path,
    mut visit: impl FnMut(
        &Path,
        &mut tar::Entry<'_, flate2::read::GzDecoder<fs::File>>,
    ) -> Result<(), String>,
) -> Result<(), String> {
    let file = fs::File::open(package).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut expanded = 0u64;
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        if path.as_os_str().is_empty()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("The update archive contains an invalid path".into());
        }
        let kind = entry.header().entry_type();
        // Native bundles currently contain only files and directories. Refuse
        // archive links/devices rather than allowing writes outside the stage.
        if !kind.is_file() && !kind.is_dir() {
            return Err("The update archive contains an unsupported entry".into());
        }
        expanded = expanded.saturating_add(entry.size());
        if expanded > 2 * 1024 * 1024 * 1024 {
            return Err("Expanded update exceeds its size limit".into());
        }
        visit(&path, &mut entry)?;
    }
    Ok(())
}

#[cfg(any(target_os = "linux", windows, test))]
fn install_binary(
    package: &Path,
    target: &Path,
    name: &str,
    header: &[u8],
) -> Result<Installed, String> {
    use std::io::Read;
    let parent = target.parent().ok_or("Cannot locate the installation")?;
    let stage = tempfile::tempdir_in(parent).map_err(|_| format!(
        "HyprCode can't write to its own folder ({}). Run the install command from hyprcode.tech again.", parent.display()
    ))?;
    let prepared = stage.path().join(name);
    let mut found = false;
    visit_archive(package, |path, entry| {
        if path.file_name() != Some(name.as_ref()) {
            return Ok(());
        }
        if found || path.components().count() != 2 || !entry.header().entry_type().is_file() {
            return Err("Expected a single program in the update archive".into());
        }
        entry.unpack(&prepared).map_err(|e| e.to_string())?;
        found = true;
        Ok(())
    })?;
    if !found {
        return Err("The update archive contains no program".into());
    }
    let mut bytes = vec![0; header.len()];
    fs::File::open(&prepared)
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes != header {
        return Err("The update has an invalid executable header".into());
    }
    #[cfg(unix)]
    fs::set_permissions(
        &prepared,
        fs::metadata(target)
            .map_err(|e| e.to_string())?
            .permissions(),
    )
    .map_err(|e| e.to_string())?;
    let backup = target.with_added_extension("old");
    let _ = fs::remove_file(&backup);
    replace(&prepared, target, &backup)?;
    if !cfg!(windows) {
        let _ = fs::remove_file(backup);
    }
    Ok(Installed::Relaunch(target.to_path_buf()))
}

#[cfg(any(target_os = "macos", test))]
fn extract_app(package: &Path, directory: &Path) -> Result<(), String> {
    let unpacked = tempfile::tempdir_in(directory).map_err(|e| e.to_string())?;
    let app = Path::new("HyprCode.app");
    let mut bundle = None;
    visit_archive(package, |path, entry| {
        let mut parts = path.components();
        let first = parts.next().ok_or("Missing archive path")?;
        let root = if path.starts_with(app) {
            app.to_path_buf()
        } else if parts.as_path().starts_with(app) {
            Path::new(first.as_os_str()).join(app)
        } else if (entry.header().entry_type().is_dir() && parts.count() == 0)
            || (entry.header().entry_type().is_file() && path.components().count() <= 2)
        {
            return Ok(());
        } else {
            return Err("The update archive contains an invalid app path".into());
        };
        if bundle.get_or_insert(root.clone()) != &root {
            return Err("The update archive contains multiple apps".into());
        }
        if !entry
            .unpack_in(unpacked.path())
            .map_err(|e| e.to_string())?
        {
            return Err("The update archive escaped its staging directory".into());
        }
        Ok(())
    })?;
    let source = unpacked
        .path()
        .join(bundle.ok_or("The update archive contains no HyprCode.app")?);
    if !source.is_dir() {
        return Err("The update archive contains no app directory".into());
    }
    fs::rename(source, directory.join(app)).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn install_mac(update: &Update, package: &Path, target: &Path) -> Result<Installed, String> {
    let parent = target.parent().ok_or("Cannot locate the app directory")?;
    let (stage, authorize) = match tempfile::Builder::new()
        .prefix(".monocode-update-")
        .tempdir_in(parent)
    {
        Ok(stage) => (stage, false),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => (
            tempfile::Builder::new()
                .prefix("monocode-update-")
                .tempdir()
                .map_err(|e| e.to_string())?,
            true,
        ),
        Err(e) => return Err(e.to_string()),
    };
    extract_app(package, stage.path())?;
    let prepared = stage.path().join("HyprCode.app");
    let plist =
        fs::read_to_string(prepared.join("Contents/Info.plist")).map_err(|e| e.to_string())?;
    for expected in [
        format!("<string>{}</string>", super::APP_ID),
        format!("<string>{}</string>", update.version),
    ] {
        if !plist.contains(&expected) {
            return Err("The downloaded app has a different identity or version".into());
        }
    }
    // Our own signature already authenticates the update, so we skip spctl.
    success(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&prepared),
        "The downloaded app signature is invalid",
    )?;
    if authorize {
        // Pass paths as quoted shell data, then quote the complete command as
        // an AppleScript string. Never interpolate an unescaped app path.
        let suffix = stage
            .path()
            .file_name()
            .ok_or("Invalid update stage")?
            .to_string_lossy();
        let next = parent.join(format!(".{suffix}.new.app"));
        let previous = parent.join(format!(".{suffix}.previous.app"));
        let quote = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"));
        let shell = format!("set -e; /usr/bin/ditto {} {}; /bin/mv {} {}; if /bin/mv {} {}; then /bin/rm -rf {}; else /bin/mv {} {}; exit 1; fi", quote(&prepared), quote(&next), quote(target), quote(&previous), quote(&next), quote(target), quote(&previous), quote(&previous), quote(target));
        let script = format!(
            "do shell script {} with administrator privileges",
            serde_json::to_string(&shell).map_err(|e| e.to_string())?
        );
        success(
            Command::new("/usr/bin/osascript").arg("-e").arg(script),
            "The app update was cancelled or failed",
        )?;
    } else {
        let backup = stage.path().join("previous.app");
        let result = replace(&prepared, target, &backup);
        if result.is_err() && backup.exists() {
            let _ = stage.keep();
        }
        result?;
    }
    Ok(Installed::Relaunch(target.join("Contents/MacOS/HyprCode")))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn archive(path: &Path, entries: &[(&str, Option<&[u8]>)]) {
        let file = fs::File::create(path).unwrap();
        let gzip = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut archive = tar::Builder::new(gzip);
        for &(name, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o755);
            if data.is_none() {
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_link_name("../../outside").unwrap();
            }
            let data = data.unwrap_or_default();
            header.set_size(data.len() as u64);
            archive.append_data(&mut header, name, data).unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn wrapped_app_skips_release_files_and_requires_a_bundle() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("package.tar.gz");
        let stage = temp.path().join("stage");
        fs::create_dir(&stage).unwrap();
        let entries: &[(&str, Option<&[u8]>)] = &[
            ("release/LICENSE", Some(b"license")),
            ("release/._HyprCode.app", Some(b"metadata")),
            ("release/HyprCode.app/Contents/MacOS/HyprCode", Some(b"app")),
        ];
        archive(&package, &entries[..2]);
        assert!(extract_app(&package, &stage).is_err());
        archive(&package, entries);
        extract_app(&package, &stage).unwrap();
        assert_eq!(fs::read_dir(&stage).unwrap().count(), 1);
        assert_eq!(
            fs::read(stage.join("HyprCode.app/Contents/MacOS/HyprCode")).unwrap(),
            b"app"
        );
    }

    #[test]
    fn app_archives_preserve_files_and_refuse_other_roots_and_links() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("package.tar.gz");
        let stage = temp.path().join("stage");
        fs::create_dir(&stage).unwrap();
        archive(
            &package,
            &[("HyprCode.app/Contents/MacOS/HyprCode", Some(b"hello"))],
        );
        extract_app(&package, &stage).unwrap();
        assert_eq!(
            fs::read(stage.join("HyprCode.app/Contents/MacOS/HyprCode")).unwrap(),
            b"hello"
        );
        archive(&package, &[("Another.app/Contents/file", Some(b"hello"))]);
        assert!(extract_app(&package, &stage).is_err());
        archive(&package, &[("HyprCode.app/escape", None)]);
        assert!(extract_app(&package, &stage).is_err());
        assert!(!temp.path().join("outside").exists());
    }
    #[test]
    fn binary_updates_validate_before_replacing_and_preserve_permissions() {
        for (name, header) in [("hyprcode", &b"\x7fELF"[..]), ("HyprCode.exe", b"MZ")] {
            let temp = tempfile::tempdir().unwrap();
            let package = temp.path().join("package.tar.gz");
            let target = temp.path().join(name);
            fs::write(&target, b"old").unwrap();
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&target, fs::Permissions::from_mode(0o751)).unwrap();
                |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777
            };
            let program = format!("release/{name}");
            let valid = (program.as_str(), Some(header));
            for entries in [
                vec![(program.as_str(), None)],
                vec![valid, valid],
                vec![(program.as_str(), Some(&b"wrong"[..]))],
                vec![("release/LICENSE", Some(header))],
            ] {
                archive(&package, &entries);
                assert!(install_binary(&package, &target, name, header).is_err());
                assert_eq!(fs::read(&target).unwrap(), b"old");
            }
            let backup = target.with_added_extension("old");
            fs::write(&backup, b"stale").unwrap();
            archive(&package, &[valid, ("release/NOTICE", Some(b"notice"))]);
            assert_eq!(
                install_binary(&package, &target, name, header).unwrap(),
                Installed::Relaunch(target.clone())
            );
            assert_eq!(fs::read(&target).unwrap(), header);
            #[cfg(unix)]
            assert_eq!(mode(&target), 0o751);
            if cfg!(windows) {
                assert_eq!(fs::read(backup).unwrap(), b"old");
            } else {
                assert!(!backup.exists());
            }
        }
    }

    #[test]
    fn failed_swap_restores_the_previous_executable() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("app");
        let backup = temp.path().join("backup");
        fs::write(&target, "old version").unwrap();
        assert!(replace(&temp.path().join("missing"), &target, &backup).is_err());
        assert_eq!(fs::read_to_string(target).unwrap(), "old version");
        assert!(!backup.exists());
    }
    #[test]
    fn successful_swap_preserves_a_backup_until_the_caller_commits() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("app");
        let prepared = temp.path().join("new");
        let backup = temp.path().join("backup");
        fs::write(&target, "old").unwrap();
        fs::write(&prepared, "new").unwrap();
        replace(&prepared, &target, &backup).unwrap();
        assert_eq!(fs::read_to_string(target).unwrap(), "new");
        assert_eq!(fs::read_to_string(backup).unwrap(), "old");
    }
}
