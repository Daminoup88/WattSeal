//! Opt-in update check. It only notifies the user that a newer release exists and never
//! downloads or replaces anything.
//!
//! The check reads the redirect of `/releases/latest` instead of calling the GitHub API.
//! GitHub resolves that URL to the newest non-pre-release tag, so the `beta` pre-release is
//! ignored by design.

use std::time::Duration;

use iced::{Task, futures::channel::oneshot};

use crate::message::Message;

const LATEST_RELEASE_URL: &str = "https://github.com/Daminoup88/WattSeal/releases/latest";
const RELEASE_PAGE_PREFIX: &str = "https://github.com/Daminoup88/WattSeal/releases/tag/";
const RELEASE_PATH_PREFIX: &str = "/Daminoup88/WattSeal/releases/tag/";
const GITHUB_ORIGIN: &str = "https://github.com";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A newer release that the user can be pointed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Tag as published, for example `v1.2.0`.
    pub version: String,
    /// Release page opened when the user clicks the notice.
    pub url: String,
}

/// Parses `v1.2.3` or `1.2.3`. Anything else (for example `beta`) is rejected.
pub fn parse_version(tag: &str) -> Option<(u64, u64, u64)> {
    let digits = tag.strip_prefix('v').unwrap_or(tag);
    let mut parts = digits.split('.');
    let major = parse_part(parts.next()?)?;
    let minor = parse_part(parts.next()?)?;
    let patch = parse_part(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn parse_part(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// Returns true only when both versions parse and `latest` is strictly greater than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// Extracts the tag from a redirect `Location`, either absolute or relative to github.com.
/// Returns `None` when the location does not point at a WattSeal release tag.
pub fn tag_from_location(location: &str) -> Option<&str> {
    let path = if let Some(rest) = location.strip_prefix(GITHUB_ORIGIN) {
        rest
    } else if location.starts_with('/') {
        location
    } else {
        return None;
    };
    let tag = path.strip_prefix(RELEASE_PATH_PREFIX)?;
    let valid = !tag.is_empty() && !tag.contains(['/', '?', '#']);
    valid.then_some(tag)
}

/// Asks GitHub for the latest release without following the redirect.
///
/// Returns `Ok(Some(_))` when a newer release exists, `Ok(None)` when up to date, and `Err`
/// when the request or the response could not be interpreted. Blocking: call it off the UI thread.
pub fn fetch_update(current: &str) -> Result<Option<UpdateInfo>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_global(Some(REQUEST_TIMEOUT))
        .user_agent(concat!("WattSeal/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();

    let response = agent.get(LATEST_RELEASE_URL).call().map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_redirection() {
        return Err(format!("unexpected HTTP status {status} from releases/latest"));
    }
    let location = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| "releases/latest redirect has no Location header".to_string())?;
    let tag = tag_from_location(location).ok_or_else(|| format!("unexpected redirect target: {location}"))?;

    if !is_newer(tag, current) {
        return Ok(None);
    }
    Ok(Some(UpdateInfo {
        version: tag.to_string(),
        url: format!("{RELEASE_PAGE_PREFIX}{tag}"),
    }))
}

/// Starts one background check and delivers the result as `Message::UpdateCheckFinished`.
/// Failures are logged once and reported as `None`, so the user sees nothing.
pub fn start_check() -> Task<Message> {
    Task::perform(run_check(), Message::UpdateCheckFinished)
}

async fn run_check() -> Option<UpdateInfo> {
    let (sender, receiver) = oneshot::channel();
    let current = env!("CARGO_PKG_VERSION");
    std::thread::spawn(move || {
        let result = fetch_update(current);
        if let Err(error) = &result {
            common::clog!("✗ Update check failed: {error}");
        }
        let _ = sender.send(result);
    });
    match receiver.await {
        Ok(Ok(info)) => info,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tags_with_or_without_v_prefix() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("v10.0.12"), Some((10, 0, 12)));
    }

    #[test]
    fn rejects_anything_that_is_not_major_minor_patch() {
        for tag in [
            "beta",
            "v1.2",
            "v1.2.3.4",
            "v1.2.x",
            "",
            "v",
            "1..2",
            "v-1.2.3",
            "v1.2.3-beta",
            " v1.2.3",
        ] {
            assert_eq!(parse_version(tag), None, "{tag:?} should be rejected");
        }
    }

    #[test]
    fn is_newer_compares_numerically() {
        assert!(is_newer("v1.2.0", "1.1.1"));
        assert!(is_newer("v1.10.0", "v1.9.9"));
        assert!(is_newer("v2.0.0", "1.99.99"));
        assert!(!is_newer("v1.1.1", "1.1.1"));
        assert!(!is_newer("v1.1.0", "1.1.1"));
    }

    #[test]
    fn is_newer_is_false_when_either_side_is_unparsable() {
        assert!(!is_newer("beta", "1.1.1"));
        assert!(!is_newer("v9.9.9", "dev"));
    }

    #[test]
    fn extracts_tag_from_absolute_and_relative_locations() {
        assert_eq!(
            tag_from_location("https://github.com/Daminoup88/WattSeal/releases/tag/v1.2.0"),
            Some("v1.2.0")
        );
        assert_eq!(
            tag_from_location("/Daminoup88/WattSeal/releases/tag/v1.2.0"),
            Some("v1.2.0")
        );
    }

    #[test]
    fn rejects_foreign_or_malformed_locations() {
        for location in [
            "https://example.com/Daminoup88/WattSeal/releases/tag/v1.2.0",
            "https://github.com.evil.test/Daminoup88/WattSeal/releases/tag/v1.2.0",
            "https://github.com/Daminoup88/WattSeal/releases/tag/",
            "https://github.com/Daminoup88/WattSeal/releases/tag/v1.2.0/extra",
            "https://github.com/Daminoup88/WattSeal/releases/tag/v1.2.0?x=1",
            "https://github.com/Daminoup88/WattSeal/releases",
            "relative/path",
            "",
        ] {
            assert_eq!(tag_from_location(location), None, "{location:?} should be rejected");
        }
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    /// Manual check against the real GitHub redirect. Run with:
    /// `cargo test -p ui live_latest_release_redirect -- --ignored --nocapture`
    #[test]
    #[ignore = "hits the network; run manually"]
    fn live_latest_release_redirect() {
        let result = fetch_update("0.0.0");
        println!("live result: {result:?}");
        let info = result
            .expect("live check should succeed")
            .expect("0.0.0 is older than any release");
        assert!(info.version.starts_with('v'));
        assert!(info.url.ends_with(&info.version));
    }
}
