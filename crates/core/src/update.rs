//! Looking for a newer release. Asks GitHub for the latest release of Halvex's own repository, only when
//! the user presses the button (or has turned the automatic check on), and sends nothing about the person.

use anyhow::{bail, Context, Result};
use std::process::Command;

pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    Available { version: String, url: String },
    /// The repository has no published release yet.
    NoReleases,
}

/// `owner/name` of the repository, from its address.
fn slug() -> String {
    REPOSITORY.trim_end_matches('/').rsplitn(3, '/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/")
}

/// The address asked. In a debug build `HALVEX_UPDATE_URL` replaces it, which is how the check is tested without a
/// network; a release build always asks the project's own repository.
pub fn release_url() -> String {
    std::env::var("HALVEX_UPDATE_URL").ok().filter(|u| cfg!(debug_assertions) && !u.is_empty()).unwrap_or_else(|| format!("https://api.github.com/repos/{}/releases/latest", slug()))
}

/// `v1.2.3`, `1.2` or `1.2.3-beta` as numbers.
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let core = text.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
    Some((parts.next()??, parts.next().flatten().unwrap_or(0), parts.next().flatten().unwrap_or(0)))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

fn parse_release(json: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    Some((v["tag_name"].as_str()?.to_string(), v["html_url"].as_str()?.to_string()))
}

/// Status code and body of a GET, through `curl`.
fn fetch(url: &str) -> Result<(u16, String)> {
    let out = Command::new("curl")
        .args(["-sS", "--max-time", "10", "-A", "halvex-update-check", "-H", "Accept: application/vnd.github+json", "-w", "\n%{http_code}", url])
        .output()
        .context("could not run curl (is it installed?)")?;
    if !out.status.success() {
        bail!("could not reach the server: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (body, code) = text.rsplit_once('\n').unwrap_or((&text, "0"));
    Ok((code.trim().parse().unwrap_or(0), body.to_string()))
}

pub fn check(current: &str) -> Result<Outcome> {
    let (status, body) = fetch(&release_url())?;
    outcome_from(status, &body, current)
}

fn outcome_from(status: u16, body: &str, current: &str) -> Result<Outcome> {
    match status {
        404 => Ok(Outcome::NoReleases),
        200 => {
            let (tag, url) = parse_release(body).context("the answer was not a release")?;
            Ok(if is_newer(&tag, current) { Outcome::Available { version: tag.trim_start_matches(['v', 'V']).to_string(), url } } else { Outcome::UpToDate })
        }
        other => bail!("the server answered {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn the_repository_address_gives_the_api_address() {
        assert_eq!(slug(), "devnixbyte/halvex");
        assert_eq!(release_url(), "https://api.github.com/repos/devnixbyte/halvex/releases/latest");
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("2.0"), Some((2, 0, 0)));
        assert_eq!(parse_version("1.10.0-beta.1"), Some((1, 10, 0)));
        assert_eq!(parse_version("nightly"), None);
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn answers_become_outcomes() {
        let release = r#"{"tag_name":"v0.3.0","html_url":"https://example.invalid/r/v0.3.0"}"#;
        assert_eq!(outcome_from(200, release, "0.1.0").unwrap(), Outcome::Available { version: "0.3.0".into(), url: "https://example.invalid/r/v0.3.0".into() });
        assert_eq!(outcome_from(200, release, "0.3.0").unwrap(), Outcome::UpToDate);
        assert_eq!(outcome_from(404, "{}", "0.1.0").unwrap(), Outcome::NoReleases);
        assert!(outcome_from(500, "", "0.1.0").is_err());
        assert!(outcome_from(200, "not json", "0.1.0").is_err());
    }

    /// The real fetch, against a server on this machine that answers once.
    #[test]
    fn a_release_is_fetched_over_http() {
        if Command::new("curl").arg("--version").output().is_err() {
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 2048];
            let n = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..n]).to_lowercase();
            let body = r#"{"tag_name":"v9.9.9","html_url":"https://example.invalid/r"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            request
        });
        let (status, body) = fetch(&format!("http://127.0.0.1:{port}/latest")).unwrap();
        assert_eq!(status, 200);
        assert_eq!(parse_release(&body).unwrap().0, "v9.9.9");
        let request = server.join().unwrap();
        // The request names the program and nothing about the person.
        assert!(request.contains("user-agent: halvex-update-check"));
        assert!(!request.contains("cookie") && !request.contains("authorization"));
    }
}
