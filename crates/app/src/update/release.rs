//! The releases of ShadowCut on GitHub.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use shadowcut_platform::{download, download_with, redirect_of, sha256};

use super::version::Version;

const HOST: &str = "github.com";
const REPOSITORY: &str = "Nitoeus/ShadowCut";
const CHECKSUMS: &str = "SHA256SUMS.txt";
const LARGEST_CHECKSUMS: usize = 64 * 1024;
const LARGEST_INSTALLER: usize = 300 * 1024 * 1024;

/// The newest release, or `None` if there is none yet.
///
/// Follows the link of the web page. The programming interface of GitHub would
/// limit how often everybody behind the same internet connection may ask.
pub fn newest() -> Result<Option<Version>> {
    let page = redirect_of(HOST, &format!("/{REPOSITORY}/releases/latest"))?;
    Ok(page.as_deref().and_then(version_of_page))
}

fn version_of_page(page: &str) -> Option<Version> {
    let (_, tag) = page.split_once("/releases/tag/")?;
    Version::parse(tag.strip_prefix('v').unwrap_or(tag))
}

/// The page with the files of a release.
pub fn page(version: Version) -> String {
    format!("https://{HOST}/{REPOSITORY}/releases/tag/v{version}")
}

/// Downloads an installer and keeps it only if its checksum is right.
pub fn fetch_installer(version: Version, progress: impl FnMut(usize, usize)) -> Result<PathBuf> {
    let name = format!("ShadowCut-{version}-Setup.exe");
    let path = |file: &str| format!("/{REPOSITORY}/releases/download/v{version}/{file}");
    let checksums = download(HOST, &path(CHECKSUMS), LARGEST_CHECKSUMS)?;
    let installer = download_with(HOST, &path(&name), LARGEST_INSTALLER, progress)?;
    verify(&String::from_utf8_lossy(&checksums), &name, &installer)?;

    let folder = folder();
    std::fs::create_dir_all(&folder).with_context(|| folder.display().to_string())?;
    let file = folder.join(name);
    std::fs::write(&file, installer).with_context(|| file.display().to_string())?;
    Ok(file)
}

/// Removes the installer of an earlier update.
pub fn clean_up() {
    // It is usually not there, and Windows cleans this place up as well.
    let _ = std::fs::remove_dir_all(folder());
}

fn folder() -> PathBuf {
    std::env::temp_dir().join("ShadowCut-Update")
}

fn verify(checksums: &str, name: &str, data: &[u8]) -> Result<()> {
    let expected = checksums
        .lines()
        .filter_map(|line| line.trim().split_once("  "))
        .find_map(|(sum, file)| (file == name).then_some(sum))
        .with_context(|| format!("{CHECKSUMS} does not name {name}"))?;
    ensure!(
        sha256(data)?.eq_ignore_ascii_case(expected),
        "the checksum of {name} is wrong"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_from_the_link() {
        let page = "https://github.com/a/b/releases/tag/v1.3.0";
        assert_eq!(version_of_page(page), Version::parse("1.3.0"));
        // GitHub leads to the list if there is no release.
        assert_eq!(version_of_page("https://github.com/a/b/releases"), None);
    }

    #[test]
    fn only_the_right_file_passes() {
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let checksums = format!("{sum}  a.exe\r\n{sum}  b.zip\r\n");
        assert!(verify(&checksums, "a.exe", b"abc").is_ok());
        assert!(verify(&checksums, "a.exe", b"abd").is_err());
        assert!(verify(&checksums, "c.exe", b"abc").is_err());
    }

    #[test]
    #[ignore = "asks GitHub"]
    fn github_answers() {
        let page = redirect_of(HOST, "/sharkdp/bat/releases/latest").unwrap();
        let version = version_of_page(&page.unwrap()).unwrap();
        let file = format!(
            "/sharkdp/bat/releases/download/v{version}/bat-v{version}-x86_64-pc-windows-msvc.zip"
        );
        let mut last = (0, 0);
        let data = download_with(HOST, &file, LARGEST_INSTALLER, |done, whole| {
            last = (done, whole);
        });
        let data = data.unwrap();
        assert!(data.starts_with(b"PK"));
        assert_eq!(last, (data.len(), data.len()));
        assert!(download(HOST, &file, 1000).is_err());
        assert_eq!(
            redirect_of(HOST, "/sharkdp/no-such-thing/releases/latest").unwrap(),
            None
        );
    }
}
