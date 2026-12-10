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

/// The end of this computer's package name: `-<platform><archive>`.
pub fn package_suffix() -> &'static str {
    if cfg!(windows) {
        "-windows-x86_64.zip"
    } else if cfg!(target_os = "macos") {
        "-macos-aarch64.tar.gz"
    } else {
        "-linux-x86_64.tar.gz"
    }
}

/// Which program a package on a release has in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The player's kjk: `kjk-<version>-<platform><archive>`.
    Game,
    /// The launcher itself, on the launcher's releases:
    /// `kjk-launcher-<version>-<platform><archive>`.
    Launcher,
    /// KJK-SDK, the level editor: `kjk-sdk-<platform>-<version><archive>`.
    Sdk,
}

/// This computer's platform as package names write it.
pub fn platform() -> &'static str {
    if cfg!(windows) {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        "macos-aarch64"
    } else {
        "linux-x86_64"
    }
}

/// This computer's archive ending: ".zip" on Windows, ".tar.gz" elsewhere.
pub fn archive() -> &'static str {
    if cfg!(windows) {
        ".zip"
    } else {
        ".tar.gz"
    }
}

/// Whether `name` is a package of `kind` for `platform` and `archive`. The
/// version in the name is what `git describe --tags --match 'v*'` printed
/// when the package was built, not the release's tag, so a pre-release's
/// package is found by its form: a `v`, a digit, and then only letters,
/// digits, `.`, `+` and `-`. The player's package is never a file whose
/// name only ends like one, such as `kjk-sdk-…` or `kjk-launcher-…`.
pub fn is_package(name: &str, kind: Kind, platform: &str, archive: &str) -> bool {
    let version = match kind {
        Kind::Game | Kind::Launcher => {
            let prefix = if kind == Kind::Game {
                "kjk-"
            } else {
                "kjk-launcher-"
            };
            name.strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(archive))
                .and_then(|rest| rest.strip_suffix(platform))
                .and_then(|rest| rest.strip_suffix('-'))
        }
        Kind::Sdk => name
            .strip_prefix("kjk-sdk-")
            .and_then(|rest| rest.strip_prefix(platform))
            .and_then(|rest| rest.strip_prefix('-'))
            .and_then(|rest| rest.strip_suffix(archive)),
    };
    version.is_some_and(is_described)
}

/// Whether `version` has the form `git describe --tags --match 'v*'` prints.
fn is_described(version: &str) -> bool {
    let mut chars = version.chars();
    chars.next() == Some('v')
        && chars.next().is_some_and(|c| c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
}

impl Release {
    /// This computer's package of `kind`, when the release has one.
    pub fn asset(&self, kind: Kind) -> Option<&Asset> {
        self.assets
            .iter()
            .find(|a| is_package(&a.name, kind, platform(), archive()))
    }

    /// The player's package for this computer.
    pub fn package(&self) -> Option<&Asset> {
        self.asset(Kind::Game)
    }

    /// KJK-SDK's package for this computer.
    pub fn sdk_package(&self) -> Option<&Asset> {
        self.asset(Kind::Sdk)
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

/// Releases of kjk this computer can install under the chosen channel,
/// newest first.
pub fn installable(list: &[Release], prereleases: bool) -> Vec<&Release> {
    installable_as(list, prereleases, Kind::Game)
}

/// Releases with a package of `kind` for this computer under the chosen
/// channel, newest first.
pub fn installable_as(list: &[Release], prereleases: bool, kind: Kind) -> Vec<&Release> {
    let mut found: Vec<&Release> = list
        .iter()
        .filter(|r| !r.draft && r.asset(kind).is_some() && (prereleases || !r.prerelease))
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
pub(crate) mod fixtures {
    use super::*;

    /// An asset named `name`, with no address and no size.
    pub fn asset(name: &str) -> Asset {
        Asset {
            name: name.into(),
            browser_download_url: String::new(),
            size: 0,
        }
    }

    /// A release of `tag` with this computer's player package, named as CI
    /// names it. The package name of a `pre-…` tag has only the part of the
    /// tag from its last `-v` on, which is what `git describe` printed.
    pub fn release(tag: &str, published: &str, prerelease: bool) -> Release {
        let described = tag.rfind("-v").map_or(tag, |at| &tag[at + 1..]);
        Release {
            tag_name: tag.into(),
            name: None,
            body: None,
            prerelease,
            draft: false,
            published_at: Some(published.into()),
            html_url: String::new(),
            assets: vec![asset(&format!("kjk-{described}{}", package_suffix()))],
        }
    }
}

#[cfg(test)]
mod tests {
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

    use super::fixtures::{asset, release};
    use super::*;

    #[test]
    fn package_names() {
        let (windows, macos, linux) = ("windows-x86_64", "macos-aarch64", "linux-x86_64");
        let cases = [
            ("kjk-v0.25.0-windows-x86_64.zip", Kind::Game, windows, true),
            (
                "kjk-v0.25.0-rc.1-15-ga9098210-macos-aarch64.tar.gz",
                Kind::Game,
                macos,
                true,
            ),
            (
                "kjk-v0.15.0-md-rc.1-linux-x86_64.tar.gz",
                Kind::Game,
                linux,
                true,
            ),
            (
                "kjk-v0.26.0-dirty-linux-x86_64.tar.gz",
                Kind::Game,
                linux,
                true,
            ),
            (
                "kjk-v0.25.0-linux-x86_64.tar.gz",
                Kind::Game,
                windows,
                false,
            ),
            ("kjk-windows-x86_64.zip", Kind::Game, windows, false),
            (
                "kjk-sdk-windows-x86_64-v0.26.0.zip",
                Kind::Game,
                windows,
                false,
            ),
            (
                "kjk-sdk-windows-x86_64-v0.26.0.zip",
                Kind::Sdk,
                windows,
                true,
            ),
            (
                "kjk-sdk-macos-aarch64-v0.26.0-rc.1.tar.gz",
                Kind::Sdk,
                macos,
                true,
            ),
            (
                "kjk-sdk-v0.26.0-windows-x86_64.zip",
                Kind::Game,
                windows,
                false,
            ),
            (
                "kjk-sdk-v0.26.0-windows-x86_64.zip",
                Kind::Sdk,
                windows,
                false,
            ),
            (
                "kjk-dlss-v0.26.0-windows-x86_64.zip",
                Kind::Game,
                windows,
                false,
            ),
            (
                "kjk-launcher-v0.5.0-windows-x86_64.zip",
                Kind::Game,
                windows,
                false,
            ),
            (
                "kjk-launcher-v0.5.0-windows-x86_64.zip",
                Kind::Launcher,
                windows,
                true,
            ),
            (
                "kjk-v0.25.0-windows-x86_64.zip",
                Kind::Launcher,
                windows,
                false,
            ),
            ("kjk-lighting-k1-c1.zip", Kind::Game, windows, false),
            ("SHA256SUMS", Kind::Game, windows, false),
        ];
        for (name, kind, platform, expected) in cases {
            let archive = if platform == windows {
                ".zip"
            } else {
                ".tar.gz"
            };
            assert_eq!(
                is_package(name, kind, platform, archive),
                expected,
                "{name} as {kind:?} for {platform}"
            );
        }
    }

    #[test]
    fn platform_parts_make_the_suffix() {
        assert_eq!(package_suffix(), format!("-{}{}", platform(), archive()));
    }

    #[test]
    fn the_sdk_is_never_the_game() {
        let mut both = release("v0.26.0", "2026-12-12T10:00:00Z", false);
        both.assets = vec![
            asset(&format!("kjk-sdk-{}-v0.26.0{}", platform(), archive())),
            asset(&format!("kjk-v0.26.0{}", package_suffix())),
            asset("SHA256SUMS"),
        ];
        assert_eq!(both.package().map(|a| &a.name), Some(&both.assets[1].name));
        assert_eq!(
            both.sdk_package().map(|a| &a.name),
            Some(&both.assets[0].name)
        );
    }

    #[test]
    fn a_release_with_only_an_sdk_is_not_installable() {
        let mut sdk_only = release("v0.26.0", "2026-12-12T10:00:00Z", false);
        sdk_only.assets = vec![
            asset(&format!("kjk-sdk-{}-v0.26.0{}", platform(), archive())),
            asset("SHA256SUMS"),
        ];
        assert!(installable(&[sdk_only], true).is_empty());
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
