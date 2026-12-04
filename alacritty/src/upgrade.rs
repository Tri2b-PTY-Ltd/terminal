//! Upgrade the installed macOS app from the Triterm GitHub release repository.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs};

use serde::Deserialize;

const REPO: &str = "Tri2b-PTY-Ltd/terminal";
const APP: &str = "Triterm.app";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    tag_name: String,
    is_draft: bool,
    is_latest: bool,
    is_prerelease: bool,
}

#[derive(Deserialize)]
struct Assets {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
}

fn release(releases: &[Release]) -> Option<&Release> {
    releases
        .iter()
        .find(|r| !r.is_draft && r.is_latest && !r.is_prerelease)
        .or_else(|| releases.iter().find(|r| !r.is_draft && !r.is_prerelease))
        .or_else(|| releases.iter().find(|r| !r.is_draft))
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ReleaseStatus {
    Ahead,
    Behind,
    Identical,
    Diverged,
}

fn can_upgrade(status: ReleaseStatus) -> io::Result<bool> {
    match status {
        ReleaseStatus::Ahead => Ok(true),
        ReleaseStatus::Behind | ReleaseStatus::Identical => Ok(false),
        ReleaseStatus::Diverged => Err(io::Error::other(
            "The latest published release is not descended from this Triterm build",
        )),
    }
}

fn mac_asset<'a>(assets: &'a [Asset], tag: &str) -> io::Result<(&'a str, &'a str)> {
    let versioned = format!("Triterm-{tag}.dmg");
    let mut candidates =
        assets.iter().filter(|asset| asset.name == "Triterm.dmg" || asset.name == versioned);
    let asset = candidates.next().ok_or_else(|| io::Error::other("Release has no Triterm DMG"))?;
    if candidates.next().is_some() {
        return Err(io::Error::other("Release has multiple matching Triterm DMGs"));
    }

    let digest = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| io::Error::other("Release asset has no valid SHA-256 digest"))?;
    Ok((&asset.name, digest))
}

fn checked(command: &mut Command, action: &str) -> io::Result<Output> {
    let output = command.output().map_err(|err| io::Error::other(format!("{action}: {err}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(format!("{action}: {} {}", output.status, detail.trim())));
    }
    Ok(output)
}

fn bundle_id(bundle: &Path) -> io::Result<Vec<u8>> {
    let output = checked(
        Command::new("/usr/bin/plutil")
            .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
            .arg(bundle.join("Contents/Info.plist")),
        "Read app bundle identifier",
    )?;
    if output.stdout.is_empty() {
        return Err(io::Error::other("Missing app bundle identifier"));
    }
    Ok(output.stdout)
}

struct MountedDmg(PathBuf);

impl Drop for MountedDmg {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil").arg("detach").arg(&self.0).output();
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let exe = fs::canonicalize(env::current_exe()?)?;
    let destination = exe
        .ancestors()
        .nth(3)
        .filter(|p| p.file_name().is_some_and(|name| name == APP))
        .filter(|bundle| bundle.join("Contents/MacOS/triterm") == exe)
        .ok_or_else(|| io::Error::other("Run upgrade from an installed Triterm.app bundle"))?;
    let original_id = bundle_id(destination)?;
    let build_commit = option_env!("TRITERM_BUILD_COMMIT").ok_or_else(|| {
        io::Error::other("This Triterm build has no source revision; install a published build first")
    })?;

    let output = checked(
        Command::new("gh").args([
            "release", "list", "--repo", REPO, "--exclude-drafts", "--limit", "100", "--json",
            "tagName,isDraft,isLatest,isPrerelease",
        ]),
        "List Triterm releases (install GitHub CLI and run gh auth login if needed)",
    )?;
    let releases: Vec<Release> = serde_json::from_slice(&output.stdout)?;
    let selected = release(&releases).ok_or_else(|| io::Error::other("No published releases"))?;
    let tag = &selected.tag_name;
    if tag.is_empty()
        || tag.starts_with('-')
        || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(io::Error::other("Unexpected Triterm release tag").into());
    }

    let comparison = format!("repos/{REPO}/compare/{build_commit}...{tag}");
    let output = checked(
        Command::new("gh").args(["api", &comparison, "--jq", ".status"]),
        "Compare installed and published Triterm builds",
    )?;
    let status = std::str::from_utf8(&output.stdout)?.trim();
    if !can_upgrade(serde_json::from_value(serde_json::Value::String(status.into()))?)? {
        println!("Triterm is already at or newer than {tag}; nothing changed.");
        return Ok(());
    }

    let stage = tempfile::Builder::new()
        .prefix(".triterm-upgrade-")
        .tempdir_in(destination.parent().unwrap())?;
    let output = checked(
        Command::new("gh").args(["release", "view", tag, "--repo", REPO, "--json", "assets"]),
        "Read Triterm release assets",
    )?;
    let assets: Assets = serde_json::from_slice(&output.stdout)?;
    let (asset, digest) = mac_asset(&assets.assets, tag)?;
    let dmg = stage.path().join("release.dmg");
    let mount = stage.path().join("mounted");
    let replacement = stage.path().join(APP);

    let kind = if selected.is_prerelease { " (prerelease)" } else { "" };
    println!("Downloading Triterm {tag}{kind}...");
    checked(
        Command::new("gh")
            .args(["release", "download", tag, "--repo", REPO, "--pattern", asset, "--output"])
            .arg(&dmg),
        "Download Triterm DMG",
    )?;
    let checksum = checked(Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(&dmg), "Hash DMG")?;
    let checksum = std::str::from_utf8(&checksum.stdout)?;
    if !checksum.split_whitespace().next().is_some_and(|hash| hash.eq_ignore_ascii_case(digest)) {
        return Err(io::Error::other("Downloaded Triterm DMG failed SHA-256 verification").into());
    }

    fs::create_dir(&mount)?;
    checked(
        Command::new("/usr/bin/hdiutil")
            .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
            .arg(&mount)
            .arg(&dmg),
        "Mount Triterm DMG",
    )?;
    let mounted = MountedDmg(mount);
    let source = mounted.0.join(APP);
    if !source.symlink_metadata()?.is_dir() || bundle_id(&source)? != original_id {
        return Err(io::Error::other("DMG does not contain the expected Triterm app").into());
    }
    checked(
        Command::new("/usr/bin/ditto").arg(&source).arg(&replacement),
        "Stage the new Triterm app",
    )?;
    checked(
        Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&replacement),
        "Verify the new Triterm app’s code signature",
    )?;
    drop(mounted);

    if bundle_id(destination)? != original_id {
        return Err(io::Error::other("The installed Triterm app changed during the upgrade").into());
    }
    let existing = CString::new(destination.as_os_str().as_bytes())?;
    let staged = CString::new(replacement.as_os_str().as_bytes())?;
    // Both paths point to complete sibling bundles on the same filesystem. RENAME_SWAP
    // exchanges them atomically, leaving the previous app intact if the operation fails.
    if unsafe { libc::renamex_np(existing.as_ptr(), staged.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    println!("Installed Triterm {tag}. Quit and reopen Triterm when ready.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(tag_name: &str, is_draft: bool, is_latest: bool, is_prerelease: bool) -> Release {
        Release { tag_name: tag_name.into(), is_draft, is_latest, is_prerelease }
    }

    #[test]
    fn stable_is_preferred_and_drafts_are_never_installed() {
        let draft = entry("draft", true, false, false);
        let dev = entry("dev", false, false, true);
        let stable = entry("stable", false, true, false);
        assert_eq!(release(&[draft, dev, stable]).unwrap().tag_name, "stable");
        assert_eq!(release(&[entry("dev", false, false, true)]).unwrap().tag_name, "dev");
        assert!(release(&[entry("draft", true, false, false)]).is_none());
    }

    #[test]
    fn only_a_descendant_release_can_replace_the_installed_build() {
        assert!(can_upgrade(ReleaseStatus::Ahead).unwrap());
        assert!(!can_upgrade(ReleaseStatus::Behind).unwrap());
        assert!(!can_upgrade(ReleaseStatus::Identical).unwrap());
        assert!(can_upgrade(ReleaseStatus::Diverged).is_err());
    }

    #[test]
    fn accepts_only_one_exact_dmg_with_a_sha256_digest() {
        let digest = format!("sha256:{}", "a".repeat(64));
        for name in ["Triterm.dmg", "Triterm-v1.2.3.dmg"] {
            let assets = [Asset { name: name.into(), digest: Some(digest.clone()) }];
            assert_eq!(mac_asset(&assets, "v1.2.3").unwrap().0, name);
        }
        let missing_digest = [Asset { name: "Triterm.dmg".into(), digest: None }];
        assert!(mac_asset(&missing_digest, "v1.2.3").is_err());
        let wrong_asset = [Asset { name: "Triterm-v1.2.2.dmg".into(), digest: Some(digest) }];
        assert!(mac_asset(&wrong_asset, "v1.2.3").is_err());
    }
}
