//! Update checks against the project's GitHub releases.
//!
//! MimiClip doesn't have a public release page yet, so `RELEASES_REPO` is
//! `None` and nothing ever goes over the network. Once the repository is
//! published, set it to `Some("owner/repo")` and the Updates page starts
//! working. Checks only *tell* you about a new version; MimiClip never
//! downloads or installs anything by itself (your package manager or
//! `./install.sh` does that).

/// `owner/repo` on GitHub, or `None` until there is a public release page.
pub const RELEASES_REPO: Option<&str> = None;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// What's new, newest first. Shown on the Updates page.
pub const CHANGELOG: &[(&str, &[&str])] = &[(
    "0.1.0",
    &[
        if cfg!(windows) {
            "Windows screen capture with an FFmpeg replay buffer"
        } else {
            "Replay buffer through GPU Screen Recorder (Wayland) or FFmpeg (X11)"
        },
        "Separate Game, Chat, Mic and Music audio tracks with a per-clip mixer",
        "Editor with trimming, splitting and an exporter that shows file sizes",
        "Hardware encoder detection and software fallback",
        "Drag clips straight into Discord, a browser or a folder",
        "Themes: Catgirl Café, Femboy Pastel, Sakura Dream, pride flags and more",
    ],
)];

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub name: String,
    pub url: String,
    pub notes: String,
    pub prerelease: bool,
}

/// Parse GitHub's `GET /repos/{repo}/releases` response.
pub fn parse_releases(json: &str) -> Result<Vec<Release>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("bad response: {e}"))?;
    let arr = v.as_array().ok_or("unexpected response")?;
    Ok(arr
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            Some(Release {
                version: tag.trim_start_matches(['v', 'V']).to_string(),
                name: r["name"].as_str().unwrap_or(tag).to_string(),
                url: r["html_url"].as_str().unwrap_or_default().to_string(),
                notes: r["body"].as_str().unwrap_or_default().to_string(),
                prerelease: r["prerelease"].as_bool().unwrap_or(false),
            })
        })
        .collect())
}

fn parts(v: &str) -> (Vec<u64>, bool) {
    let v = v.trim_start_matches(['v', 'V']);
    let (core, pre) = match v.split_once('-') {
        Some((c, _)) => (c, true),
        None => (v, false),
    };
    (core.split('.').map(|p| p.parse().unwrap_or(0)).collect(), pre)
}

/// Is `candidate` a newer version than `current`? (semver-ish: 1.2.10 > 1.2.9,
/// and 1.0.0 > 1.0.0-beta.)
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (mut a, a_pre) = parts(candidate);
    let (mut b, b_pre) = parts(current);
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    match a.cmp(&b) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => b_pre && !a_pre,
    }
}

/// Newest release on the chosen channel that's newer than this build.
pub fn newest(releases: &[Release], beta: bool, current: &str) -> Option<Release> {
    releases
        .iter()
        .filter(|r| beta || !r.prerelease)
        .filter(|r| is_newer(&r.version, current))
        .fold(None::<&Release>, |best, r| match best {
            Some(b) if !is_newer(&r.version, &b.version) => Some(b),
            _ => Some(r),
        })
        .cloned()
}

/// Ask GitHub (via curl, so MimiClip needs no TLS stack of its own).
/// Ok(None) means "you're up to date".
pub fn check(beta: bool) -> Result<Option<Release>, String> {
    let Some(repo) = RELEASES_REPO else {
        return Err("Update checks aren't set up yet.".into());
    };
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=20");
    let out = crate::process::command("curl")
        .args(["-fsSL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", "-A", "MimiClip-update-check", &url])
        .output()
        .map_err(|_| "curl isn't installed".to_string())?;
    if !out.status.success() {
        return Err(format!("couldn't reach GitHub ({})", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let list = parse_releases(&String::from_utf8_lossy(&out.stdout))?;
    Ok(newest(&list, beta, CURRENT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(!is_newer("1.0.0-beta.2", "1.0.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1"));
    }

    #[test]
    fn picks_newest_on_channel() {
        let json = r#"[
            {"tag_name":"v0.3.0-beta.1","name":"Beta","html_url":"u3","body":"","prerelease":true,"draft":false},
            {"tag_name":"v0.2.1","name":"Fixes","html_url":"u21","body":"notes","prerelease":false,"draft":false},
            {"tag_name":"v0.2.0","name":"Big","html_url":"u2","body":"","prerelease":false,"draft":false},
            {"tag_name":"v9.9.9","name":"Draft","html_url":"x","body":"","prerelease":false,"draft":true}
        ]"#;
        let list = parse_releases(json).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(newest(&list, false, "0.1.0").unwrap().version, "0.2.1");
        assert_eq!(newest(&list, true, "0.1.0").unwrap().version, "0.3.0-beta.1");
        assert_eq!(newest(&list, false, "0.2.1"), None);
    }
}
