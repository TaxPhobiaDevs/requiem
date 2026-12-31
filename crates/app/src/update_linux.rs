//! Updating the Linux app: the AppImage replaced by the next one, or the
//! release tarball unpacked in place.
//!
//! An AppImage is one file ([`appimage`]): the next release's is downloaded
//! beside it, checked against its `.sha256`, and renamed over it when the app
//! quits (the running one stays mounted from the old file).
//!
//! From the tarball, the app runs from the folder its tarball was unpacked into (the binary,
//! ffmpeg, lib/, the desktop entry). An update is the next release's tarball:
//! found on GitHub (the newest release that has one: not every release is
//! built for Linux), downloaded and checked against its `.sha256`, and
//! unpacked beside the folder. When the app quits, the folder's contents are
//! swapped for the new ones (the running binary can be replaced: Linux keeps
//! the old file for as long as it runs), and the new version is started if
//! asked to. Nothing else is needed: no installer, no admin rights — as long
//! as the folder is the user's to write to.
//!
//! A development build (run from `target/`) has nothing to update.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

const TARBALL: &str = "Requiem-linux-x64.tar.gz";
const APPIMAGE: &str = "Requiem-linux-x64.AppImage";

/// The AppImage this copy runs from, if it runs from one.
fn appimage() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    appimage_of(&exe, std::env::var_os("APPIMAGE")?.into(), Path::new(&std::env::var_os("APPDIR")?))
}

/// `appimage`, if `exe` is inside its mount, `appdir`: a tarball's copy
/// started from another AppImage (a terminal, a launcher) has its variables.
fn appimage_of(exe: &Path, appimage: PathBuf, appdir: &Path) -> Option<PathBuf> {
    (!appdir.as_os_str().is_empty() && exe.starts_with(appdir)).then_some(appimage)
}

/// What starts Requiem again, for the desktop's and autostart entries: an
/// AppImage's own binary is in a mount that's gone once it quits, so there
/// it's the AppImage.
pub fn program() -> std::io::Result<PathBuf> {
    appimage().map_or_else(std::env::current_exe, Ok)
}

/// The installed app we can update: the AppImage, or the folder the binary is
/// in (unpacked from a release).
pub fn install_path() -> Option<PathBuf> {
    if let Some(appimage) = appimage() {
        return Some(appimage);
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    // A build, not a release: `target/debug`, `target/release`.
    if dir.components().any(|c| c.as_os_str() == "target") {
        return None;
    }
    // A release folder has the desktop entry beside the binary.
    if !dir.join("io.github.taxphobiadevs.Requiem.desktop").is_file() {
        return None;
    }
    Some(dir)
}

/// Where an update to `install` is downloaded, beside it.
fn staging(install: &Path) -> Option<PathBuf> {
    let name = if install.is_file() { ".requiem-appimage-update" } else { ".requiem-update" };
    Some(install.parent()?.join(name))
}

/// Whether the install (and the folder it's in, where the new version is
/// downloaded) can be written: not when it's somewhere like /opt.
pub fn writable(install: &Path) -> bool {
    let probe = |d: &Path| {
        let f = d.join(format!(".requiem-write-test-{}", std::process::id()));
        let ok = std::fs::write(&f, b"").is_ok();
        let _ = std::fs::remove_file(&f);
        ok
    };
    (install.is_file() || probe(install)) && install.parent().is_some_and(probe)
}

/// A release with a download for this install.
pub struct Release {
    pub version: String,
    download: String,
    checksum: String,
}

/// The newest release that has this install's kind of download, if it's newer
/// than `current`.
pub fn check(current: &str, install: &Path) -> Result<Option<Release>> {
    let name = if install.is_file() { APPIMAGE } else { TARBALL };
    let newest = crate::update::releases(10)?.into_iter().find_map(|r| {
        let url = |name: &str| r.asset(name);
        Some(Release {
            version: r.tag_name.trim_start_matches('v').to_owned(),
            download: url(name)?,
            checksum: url(&format!("{name}.sha256"))?,
        })
    });
    Ok(newest.filter(|r| newer(&r.version, current)))
}

/// Whether version `a` is newer than `b` ("1.10.0" > "1.9.2").
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split(['.', '-']).map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}

/// Download `release` beside the install, checked against its checksum, and
/// unpack it there if it's a tarball. `progress` gets 0 to 100. Returns what
/// [`apply`] puts in place: the new AppImage, or the unpacked folder.
pub fn download(release: &Release, install: &Path, mut progress: impl FnMut(u8)) -> Result<PathBuf> {
    let staging = staging(install).context("the app has no parent folder")?;
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).context("can't write next to the app")?;

    let expected = ureq::get(&release.checksum).header("User-Agent", "Requiem-updater").call()?.body_mut().read_to_string()?;
    let expected = expected.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    if expected.len() != 64 {
        bail!("the release's checksum file is malformed");
    }

    let mut response = ureq::get(&release.download).header("User-Agent", "Requiem-updater").call()?;
    let total = response.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    let mut body = response.body_mut().with_config().limit(1 << 30).reader();
    let file_path = staging.join("download");
    let mut file = std::fs::File::create(&file_path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut got = 0u64;
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut file, &buf[..n])?;
        hasher.update(&buf[..n]);
        got += n as u64;
        if let Some(total) = total.filter(|t| *t > 0) {
            progress((got * 100 / total).min(100) as u8);
        }
    }
    drop(file);
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != expected {
        let _ = std::fs::remove_dir_all(&staging);
        bail!("the download was damaged (its checksum doesn't match)");
    }

    if install.is_file() {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file_path, std::fs::Permissions::from_mode(0o755))?;
        // The version first: the AppImage under its name is a ready update.
        std::fs::write(staging.join("version"), &release.version)?;
        let ready = staging.join(APPIMAGE);
        std::fs::rename(&file_path, &ready)?;
        return Ok(ready);
    }

    // `tar` is part of every Linux system, like `ls`. Unpacked aside, then
    // renamed into place: an update half unpacked (the app quit meanwhile) is
    // never taken for a ready one ([`pending`]).
    let partial = staging.join("unpacking");
    std::fs::create_dir_all(&partial)?;
    let status = Command::new("tar").arg("-xzf").arg(&file_path).arg("-C").arg(&partial).status().context("couldn't run tar")?;
    if !status.success() {
        bail!("couldn't unpack the update");
    }
    let _ = std::fs::remove_file(&file_path);
    if !partial.join("Requiem-linux-x64").join("requiem").is_file() {
        bail!("the update doesn't contain the app");
    }
    let unpacked = staging.join("Requiem-linux-x64");
    std::fs::rename(partial.join("Requiem-linux-x64"), &unpacked)?;
    let _ = std::fs::remove_dir(&partial);
    Ok(unpacked)
}

/// An update downloaded earlier and not put in place (the app didn't quit
/// normally since), with its version: the AppImage's is noted beside it, the
/// folder's is in its README.
pub fn pending(install: &Path) -> Option<(PathBuf, String)> {
    let staging = staging(install)?;
    let (ready, version) = if install.is_file() {
        let ready = Some(staging.join(APPIMAGE)).filter(|p| p.is_file())?;
        (ready, std::fs::read_to_string(staging.join("version")).ok()?)
    } else {
        let unpacked = staging.join("Requiem-linux-x64");
        if !unpacked.join("requiem").is_file() {
            return None;
        }
        let readme = std::fs::read_to_string(unpacked.join("README.txt")).ok()?;
        let version = readme.lines().next()?.split_whitespace().nth(1)?.to_owned();
        (unpacked, version)
    };
    newer(&version, env!("CARGO_PKG_VERSION")).then_some((ready, version))
}

/// At launch, before anything else: an update downloaded last time but never
/// put in place (the app was killed, or the computer shut down) goes in now,
/// and the new version starts in our place — so a launch is never one
/// version behind. Returns true when it did (the caller exits).
pub fn apply_pending_at_launch() -> bool {
    let Some(install) = install_path() else { return false };
    let Some((ready, version)) = pending(&install) else { return false };
    log::info!("installing version {version}, downloaded last time");
    match apply(&ready, &install, true) {
        Ok(()) => true,
        Err(e) => {
            log::error!("couldn't install the update: {e:#}");
            false
        }
    }
}

/// Put the downloaded update in place of the AppImage, or of the install
/// folder's contents, and start it if `restart`. Run once the app has shut
/// down. Each file is moved over its old self (an atomic rename per file);
/// what the new version no longer has is left alone.
pub fn apply(ready: &Path, install: &Path, restart: bool) -> Result<()> {
    let appimage = ready.is_file();
    if appimage {
        std::fs::rename(ready, install).with_context(|| format!("couldn't replace {}", install.display()))?;
    } else {
        move_into(ready, install)?;
    }
    if let Some(staging) = ready.parent() {
        let _ = std::fs::remove_dir_all(staging);
    }
    if restart {
        let program = if appimage { install.to_owned() } else { install.join("requiem") };
        // With the arguments we were started with (`--background` from autostart).
        Command::new(program).args(std::env::args_os().skip(1)).spawn().context("couldn't start the new version")?;
    }
    Ok(())
}

/// Move everything in `from` into `to`, replacing files of the same name.
fn move_into(from: &Path, to: &Path) -> Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            std::fs::create_dir_all(&target)?;
            move_into(&entry.path(), &target)?;
        } else {
            std::fs::rename(entry.path(), &target).with_context(|| format!("couldn't replace {}", target.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("1.10.0", "1.9.2"));
        assert!(newer("2.0.0", "1.99.99"));
        assert!(!newer("1.7.0", "1.7.0"));
        assert!(!newer("1.6.0", "1.7.0"));
        assert!(newer("1.7.1", "1.7.0-local"));
    }

    #[test]
    fn appimage_needs_its_own_mount() {
        let image = PathBuf::from("/home/me/Requiem.AppImage");
        let mount = Path::new("/tmp/.mount_Requie1");
        assert_eq!(appimage_of(&mount.join("usr/bin/requiem"), image.clone(), mount), Some(image.clone()));
        assert_eq!(appimage_of(Path::new("/home/me/Requiem/requiem"), image.clone(), mount), None);
        assert_eq!(appimage_of(Path::new("/home/me/Requiem/requiem"), image, Path::new("")), None);
    }

    #[test]
    fn update_replaces_the_appimage() {
        let root = std::env::temp_dir().join(format!("requiem-appimage-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // Renamed by its owner: the update keeps that name.
        let image = root.join("Requiem.AppImage");
        std::fs::write(&image, "old").unwrap();
        let staging = staging(&image).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join(APPIMAGE), "new").unwrap();
        std::fs::write(staging.join("version"), "999.0.0").unwrap();
        let (ready, version) = pending(&image).unwrap();
        assert_eq!(version, "999.0.0");
        apply(&ready, &image, false).unwrap();
        assert_eq!(std::fs::read_to_string(&image).unwrap(), "new");
        assert!(!staging.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_replaces_files_in_place() {
        let root = std::env::temp_dir().join(format!("hc-update-test-{}", std::process::id()));
        let (old, new) = (root.join("app"), root.join(".requiem-update").join("Requiem-linux-x64"));
        std::fs::create_dir_all(old.join("lib")).unwrap();
        std::fs::create_dir_all(new.join("lib")).unwrap();
        std::fs::write(old.join("requiem"), "old").unwrap();
        std::fs::write(old.join("lib/a.so"), "old").unwrap();
        std::fs::write(old.join("mine.txt"), "kept").unwrap();
        std::fs::write(new.join("requiem"), "new").unwrap();
        std::fs::write(new.join("lib/a.so"), "new").unwrap();
        std::fs::write(new.join("lib/b.so"), "new").unwrap();
        apply(&new, &old, false).unwrap();
        assert_eq!(std::fs::read_to_string(old.join("requiem")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old.join("lib/a.so")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old.join("lib/b.so")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old.join("mine.txt")).unwrap(), "kept");
        assert!(!root.join(".requiem-update").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
