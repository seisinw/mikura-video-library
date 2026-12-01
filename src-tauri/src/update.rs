//! Check GitHub for a newer release.
//!
//! Only the "latest release" endpoint of this repository is queried; nothing
//! about the user's videos or folders is sent.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::tls::{TlsConfig, TlsProvider};

pub const REPO: &str = "seisinw/mikura-video-library";
pub const RELEASES_PAGE: &str = "https://github.com/seisinw/mikura-video-library/releases";

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub newer: bool,
    pub url: String,
    pub published_at: Option<String>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    published_at: Option<String>,
}

/// "v1.2.3", "1.2", "1.2.3-beta" -> (1, 2, 3). Pre-release / build suffixes are ignored.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Only this repository's release pages may be opened from the app.
pub fn is_release_url(url: &str) -> bool {
    url == RELEASES_PAGE || url.starts_with(&format!("{RELEASES_PAGE}/"))
}

fn fetch_latest() -> Result<Release, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        // Windows' own TLS (SChannel): no C toolchain needed to build.
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).build())
        .build();
    let agent: ureq::Agent = config.into();
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let result = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", concat!("mikura-video-library/", env!("CARGO_PKG_VERSION")))
        .call();
    match result {
        Ok(mut resp) => {
            let body = resp.body_mut().read_to_string().map_err(|e| format!("応答を読めませんでした（{e}）"))?;
            serde_json::from_str(&body).map_err(|e| format!("応答を解析できませんでした（{e}）"))
        }
        Err(ureq::Error::StatusCode(404)) => Err("公開されているリリースがまだありません".into()),
        Err(ureq::Error::StatusCode(403 | 429)) => {
            Err("GitHub への問い合わせ回数の上限に達しました。しばらくしてから試してください".into())
        }
        Err(e) => Err(format!("GitHub に接続できませんでした（{e}）")),
    }
}

pub fn check(current: &str) -> UpdateInfo {
    match fetch_latest() {
        Ok(r) => UpdateInfo {
            current: current.to_string(),
            newer: is_newer(&r.tag_name, current),
            url: if is_release_url(&r.html_url) { r.html_url } else { RELEASES_PAGE.to_string() },
            latest: Some(r.tag_name),
            published_at: r.published_at,
            error: None,
        },
        Err(e) => UpdateInfo {
            current: current.to_string(),
            latest: None,
            newer: false,
            url: RELEASES_PAGE.to_string(),
            published_at: None,
            error: Some(e),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("v0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("V2.0.1-beta.1"), Some((2, 0, 1)));
        assert_eq!(parse_version("release"), None);
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("nightly", "0.1.0"));
    }

    #[test]
    fn only_this_repos_release_pages_can_be_opened() {
        assert!(is_release_url("https://github.com/seisinw/mikura-video-library/releases"));
        assert!(is_release_url("https://github.com/seisinw/mikura-video-library/releases/tag/v0.2.0"));
        assert!(!is_release_url("https://github.com/seisinw/mikura-video-library/releases.evil.example"));
        assert!(!is_release_url("https://example.com/"));
        assert!(!is_release_url("file:///C:/Windows/System32/calc.exe"));
    }
}
