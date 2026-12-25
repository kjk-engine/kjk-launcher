//! The release list from GitHub, cached with its ETag so that checking
//! again costs nothing against the API's rate limit when nothing changed.

use crate::config::{write_atomic, Config, Paths, REPO, USER_AGENT};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// The end of this computer's package name. A pre-release's package is
/// named by `git describe`, not by its tag, so the suffix is what matches.
pub fn package_suffix() -> &'static str {
    if cfg!(windows) {
        "-windows-x86_64.zip"
    } else if cfg!(target_os = "macos") {
        "-macos-aarch64.tar.gz"
    } else {
        "-linux-x86_64.tar.gz"
    }
}

/// Whether `name` names a file in the folder that the launcher puts it in,
/// and not one in another folder.
pub(crate) fn is_file_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && !name.contains("..")
}

/// How the names of kjk Studio's packages start.
pub(crate) const STUDIO: &str = "kjk-studio-";

/// Whether `name` is the package of kjk Studio for the system `os` and the
/// processor `arch`, such as `kjk-studio-windows-x86_64-v0.27.0.zip`. Unlike
/// in the name of kjk's package, the version comes last.
fn is_studio_package(name: &str, os: &str, arch: &str) -> bool {
    let version = (name.strip_prefix(STUDIO))
        .and_then(|rest| rest.strip_prefix(os)?.strip_prefix('-'))
        .and_then(|rest| rest.strip_prefix(arch)?.strip_prefix("-v"));
    version.is_some_and(|version| {
        version.starts_with(|c: char| c.is_ascii_digit())
            && is_file_name(name)
            && (version.ends_with(".zip") || version.ends_with(".tar.gz"))
    })
}

impl Release {
    pub fn package(&self) -> Option<&Asset> {
        self.assets
            .iter()
            .find(|a| a.name.ends_with(package_suffix()) && !a.name.starts_with(STUDIO))
    }

    /// The package of kjk Studio for this computer, when the release has one.
    pub fn studio_package(&self) -> Option<&Asset> {
        use std::env::consts::{ARCH, OS};
        (self.assets.iter()).find(|asset| is_studio_package(&asset.name, OS, ARCH))
    }

    pub fn sums(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == "SHA256SUMS")
    }

    pub fn date(&self) -> &str {
        date(self.published_at.as_deref())
    }

    pub fn notes(&self) -> &str {
        self.body
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
            .unwrap_or("(no release notes)")
    }
}

pub fn date(published_at: Option<&str>) -> &str {
    published_at.and_then(|p| p.get(..10)).unwrap_or("")
}

/// "14 November 2026" for a publish date such as "2026-11-14T10:00:00Z";
/// "" when there is none.
pub fn long_date(published_at: Option<&str>) -> String {
    chrono::NaiveDate::parse_from_str(date(published_at), "%Y-%m-%d")
        .map(|day| day.format("%-d %B %Y").to_string())
        .unwrap_or_default()
}

pub fn semver(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

/// Orders two versions by their numbers when both tags are version
/// numbers, else by when they were published (`pre-<branch>-…` tags).
pub fn compare(
    a_tag: &str,
    a_published: Option<&str>,
    b_tag: &str,
    b_published: Option<&str>,
) -> Ordering {
    match (semver(a_tag), semver(b_tag)) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => a_published.unwrap_or("").cmp(b_published.unwrap_or("")),
    }
}

pub struct Releases {
    pub list: Vec<Release>,
    /// GitHub answered (fresh or "not modified").
    pub online: bool,
    /// Why GitHub could not be asked.
    pub problem: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    etag: Option<String>,
    releases: Vec<Release>,
}

fn read_cache(file: &Path) -> Cache {
    fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The releases seen at the last check, without asking GitHub.
pub fn cached(paths: &Paths) -> Vec<Release> {
    cached_in(&paths.cache_file)
}

/// The releases kept in `cache_file`, without asking GitHub.
pub fn cached_in(cache_file: &Path) -> Vec<Release> {
    read_cache(cache_file).releases
}

pub fn agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(timeout)
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build()
        .into()
}

/// Asks GitHub for kjk's releases; falls back to the cache when offline.
pub fn fetch(paths: &Paths) -> Releases {
    fetch_from(REPO, &paths.cache_file)
}

/// Asks GitHub for the releases of `repo`, cached in `cache_file`; falls
/// back to the cache when offline.
pub fn fetch_from(repo: &str, cache_file: &Path) -> Releases {
    let cache = read_cache(cache_file);
    // KJK_LAUNCHER_OFFLINE=1 acts as if GitHub could not be reached, to
    // check the launcher without a network.
    let offline = std::env::var("KJK_LAUNCHER_OFFLINE").is_ok_and(|v| v == "1");
    let answer = if offline {
        Err("offline (KJK_LAUNCHER_OFFLINE)".to_string())
    } else {
        fetch_network(repo, &cache)
    };
    match answer {
        Ok(Some((etag, list))) => {
            let fresh = Cache {
                etag,
                releases: list,
            };
            if let Ok(json) = serde_json::to_vec(&fresh) {
                let _ = write_atomic(cache_file, &json);
            }
            Releases {
                list: fresh.releases,
                online: true,
                problem: None,
            }
        }
        Ok(None) => Releases {
            list: cache.releases,
            online: true,
            problem: None,
        },
        Err(problem) => Releases {
            list: cache.releases,
            online: false,
            problem: Some(problem),
        },
    }
}

/// A fresh list and its ETag; `None` when GitHub says nothing changed.
type Fresh = Option<(Option<String>, Vec<Release>)>;

fn fetch_network(repo: &str, cache: &Cache) -> Result<Fresh, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=100");
    let mut request = agent(Some(Duration::from_secs(10)))
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if !cache.releases.is_empty() {
        if let Some(etag) = &cache.etag {
            request = request.header("If-None-Match", etag);
        }
    }
    if let Ok(token) = std::env::var("KJK_LAUNCHER_GITHUB_TOKEN") {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    let mut response = request
        .call()
        .map_err(|e| format!("could not reach GitHub ({e})"))?;
    match response.status().as_u16() {
        304 => Ok(None),
        200 => {
            let etag = response
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            let text = response
                .body_mut()
                .with_config()
                .limit(64 * 1024 * 1024)
                .read_to_string()
                .map_err(|e| format!("could not read GitHub's answer ({e})"))?;
            let list: Vec<Release> = serde_json::from_str(&text)
                .map_err(|e| format!("could not read GitHub's answer ({e})"))?;
            Ok(Some((etag, list)))
        }
        403 | 429 => Err("GitHub's rate limit was reached; try again in a while".into()),
        status => Err(format!("GitHub answered {status}")),
    }
}

/// Releases this computer can install under the chosen channel, newest first.
pub fn installable(list: &[Release], prereleases: bool) -> Vec<&Release> {
    let mut found: Vec<&Release> = list
        .iter()
        .filter(|r| !r.draft && r.package().is_some() && (prereleases || !r.prerelease))
        .collect();
    found.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    found
}

pub fn newest<'a>(list: &[&'a Release]) -> Option<&'a Release> {
    list.iter().copied().max_by(|a, b| {
        compare(
            &a.tag_name,
            a.published_at.as_deref(),
            &b.tag_name,
            b.published_at.as_deref(),
        )
    })
}

/// The newest release under the channel that is `since` or a later version. A
/// build from a branch has no version number, so it never counts.
pub fn newest_since<'a>(
    list: &'a [Release],
    prereleases: bool,
    since: &str,
) -> Option<&'a Release> {
    let since = semver(since);
    let mut found = installable(list, prereleases);
    found.retain(|release| semver(&release.tag_name).is_some_and(|tag| Some(tag) >= since));
    newest(&found)
}

/// The release to offer: the newest under the channel, when it is newer
/// than `current` (tag, publish date), not skipped, and not pinned.
pub fn offer<'a>(
    list: &'a [Release],
    config: &Config,
    current: Option<(&str, Option<&str>)>,
) -> Option<&'a Release> {
    if config.pinned {
        return None;
    }
    let newest = newest(&installable(list, config.prereleases))?;
    if config.skipped.as_deref() == Some(newest.tag_name.as_str()) {
        return None;
    }
    match current {
        None => Some(newest),
        // The player picked their own build on purpose.
        Some((tag, _)) if crate::own::is_own(tag) => None,
        Some((tag, published)) => {
            let newer = compare(
                &newest.tag_name,
                newest.published_at.as_deref(),
                tag,
                published,
            ) == Ordering::Greater;
            newer.then_some(newest)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn long_dates() {
        for (published, shown) in [
            (Some("2026-11-14T10:00:00Z"), "14 November 2026"),
            (Some("2026-01-02"), "2 January 2026"),
            (None, ""),
        ] {
            assert_eq!(super::long_date(published), shown);
        }
    }

    use super::*;

    /// A release with a package of kjk for this computer.
    pub(crate) fn release(tag: &str, published: &str, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            name: None,
            body: None,
            prerelease,
            draft: false,
            published_at: Some(published.into()),
            html_url: String::new(),
            assets: vec![asset(format!("kjk-{tag}{}", package_suffix()))],
        }
    }

    fn asset(name: String) -> Asset {
        Asset {
            name,
            browser_download_url: String::new(),
            size: 0,
        }
    }

    /// The release with a package of kjk Studio for this computer.
    pub(crate) fn with_studio(mut release: Release) -> Release {
        use std::env::consts::{ARCH, OS};
        let archive = if cfg!(windows) { "zip" } else { "tar.gz" };
        let tag = &release.tag_name;
        let name = format!("kjk-studio-{OS}-{ARCH}-{tag}.{archive}");
        release.assets.push(asset(name));
        release
    }

    #[test]
    fn finds_the_studio_package_of_one_computer() {
        let mac = ("macos", "aarch64");
        let windows = ("windows", "x86_64");
        let linux = ("linux", "x86_64");
        let arm_linux = ("linux", "aarch64");
        for (name, of) in [
            ("kjk-studio-macos-aarch64-v0.27.0.tar.gz", Some(mac)),
            ("kjk-studio-macos-aarch64-v0.27.0.zip", Some(mac)),
            ("kjk-studio-windows-x86_64-v0.27.0.zip", Some(windows)),
            ("kjk-studio-linux-x86_64-v0.27.0-rc.1.tar.gz", Some(linux)),
            (
                "kjk-studio-linux-x86_64-v0.26.0-40-g6d6b576.tar.gz",
                Some(linux),
            ),
            ("kjk-studio-linux-aarch64-v0.27.0.tar.gz", Some(arm_linux)),
            ("kjk-studio-linux-x86_64-v0.27.0.tar.gz.sig", None),
            ("kjk-studio-linux-x86_64-debug.tar.gz", None),
            ("kjk-v0.27.0-linux-x86_64.tar.gz", None),
            ("kjk-studio-v0.27.0-linux-x86_64.tar.gz", None),
            // These names lead to another folder.
            ("kjk-studio-linux-x86_64-v0/../../0.27.0.tar.gz", None),
            ("kjk-studio-windows-x86_64-v0\\0.27.0.zip", None),
        ] {
            for computer in [mac, windows, linux, arm_linux] {
                let found = is_studio_package(name, computer.0, computer.1);
                assert_eq!(found, of == Some(computer), "{name} on {computer:?}");
            }
        }
    }

    #[test]
    fn a_studio_package_is_never_taken_for_kjk() {
        let mut only_studio = release("v0.27.0", "2027-01-10T10:00:00Z", false);
        only_studio.assets = [
            asset(format!("kjk-studio-v0.27.0{}", package_suffix())),
            asset(format!("kjk-studio{}", package_suffix())),
        ]
        .to_vec();
        assert!(only_studio.package().is_none());
        assert!(installable(&[only_studio], true).is_empty());

        let mut both = with_studio(release("v0.27.0", "2027-01-10T10:00:00Z", false));
        both.assets.reverse();
        let kjk = both.package().map(|package| package.name.clone());
        assert_eq!(kjk, Some(format!("kjk-v0.27.0{}", package_suffix())));
        assert!(both.studio_package().is_some());
    }

    #[test]
    fn names_only_a_release_with_the_wanted_version() {
        let old = [
            release("v0.25.0", "2026-12-09T16:28:20Z", false),
            release("v0.26.0-rc.3", "2026-12-19T21:07:15Z", true),
            release("pre-feat-x-v0.26.0-3-gabc", "2026-12-20T10:00:00Z", true),
        ];
        let first = release("v0.26.0", "2026-12-28T10:00:00Z", false);
        let next = release("v0.27.0-rc.1", "2027-01-05T10:00:00Z", true);
        let with_first = [&old[..], &[first]].concat();
        let with_next = [&with_first[..], &[next]].concat();
        for (list, prereleases, wanted) in [
            (&old[..], true, None),
            (&with_first, true, Some("v0.26.0")),
            (&with_next, false, Some("v0.26.0")),
            (&with_next, true, Some("v0.27.0-rc.1")),
        ] {
            let found = newest_since(list, prereleases, "0.26.0");
            assert_eq!(found.map(|r| r.tag_name.as_str()), wanted);
        }
    }

    #[test]
    fn offers_only_newer_stable() {
        let list = vec![
            release("pre-feat-x-v0.19.0-3-gabc", "2026-11-17T10:00:00Z", true),
            release("v0.19.0", "2026-11-16T19:46:12Z", false),
            release("v0.18.5", "2026-11-15T18:55:16Z", false),
        ];
        let mut config = Config::default();
        let offered = offer(
            &list,
            &config,
            Some(("v0.18.5", Some("2026-11-15T18:55:16Z"))),
        );
        assert_eq!(offered.map(|r| r.tag_name.as_str()), Some("v0.19.0"));
        assert!(offer(&list, &config, Some(("v0.19.0", None))).is_none());

        config.prereleases = true;
        let offered = offer(
            &list,
            &config,
            Some(("v0.19.0", Some("2026-11-16T19:46:12Z"))),
        );
        assert_eq!(
            offered.map(|r| r.tag_name.as_str()),
            Some("pre-feat-x-v0.19.0-3-gabc")
        );

        config.skipped = Some("pre-feat-x-v0.19.0-3-gabc".into());
        assert!(offer(
            &list,
            &config,
            Some(("v0.19.0", Some("2026-11-16T19:46:12Z")))
        )
        .is_none());

        config.skipped = None;
        config.pinned = true;
        assert!(offer(&list, &config, Some(("v0.18.5", None))).is_none());
    }

    #[test]
    fn semver_beats_dates_for_backports() {
        // A v0.18.6 published after v0.19.0 is still older.
        assert_eq!(
            compare("v0.18.6", Some("2026-11-18"), "v0.19.0", Some("2026-11-16")),
            Ordering::Less
        );
        assert_eq!(
            compare("v0.19.0", None, "v0.19.0-rc.1", None),
            Ordering::Greater
        );
    }
}
