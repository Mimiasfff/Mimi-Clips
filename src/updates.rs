const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

pub const CHANGELOG: &[(&str, &[&str])] = &[(
    "0.1.0",
    &[
        "Save full or short replays and mark moments as you play",
        "Trim, split and slow down sections with a four-track audio mixer",
        "Review audio waveforms and frame drops, then export in landscape or 9:16",
        "Make size-limited Discord copies and drag clips into other apps on Windows or Wayland",
        "Capture screenshots, crop and draw on a copy",
        "Low-space warnings and automatic recorder restarts",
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

pub fn parse_releases(json: &str) -> Result<Vec<Release>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("bad response: {e}"))?;
    let arr = v.as_array().ok_or("unexpected response")?;
    Ok(arr
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let parsed = version(tag)?;
            let url = r["html_url"].as_str().unwrap_or_default();
            Some(Release {
                version: tag.trim_start_matches(['v', 'V']).to_string(),
                name: r["name"].as_str().unwrap_or(tag).to_string(),
                url: if url.starts_with(&format!("{REPOSITORY}/releases/tag/")) {
                    url.to_owned()
                } else {
                    format!("{REPOSITORY}/releases")
                },
                notes: r["body"].as_str().unwrap_or_default().to_string(),
                prerelease: !parsed.pre.is_empty() || r["prerelease"].as_bool().unwrap_or(false),
            })
        })
        .collect())
}

fn version(tag: &str) -> Option<semver::Version> {
    semver::Version::parse(tag.trim_start_matches(['v', 'V'])).ok()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((version(candidate), version(current)), (Some(a), Some(b)) if a.cmp_precedence(&b).is_gt())
}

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

pub fn check(beta: bool) -> Result<Option<Release>, String> {
    let Some(repo) = REPOSITORY.strip_prefix("https://github.com/") else {
        return Err("Update checks aren't set up yet.".into());
    };
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=20");
    let out = crate::process::command("curl")
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-A",
            "MimiClip-update-check",
            &url,
        ])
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
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(is_newer("0.2.0-beta.10", "0.2.0-beta.2"));
        assert!(!is_newer("1.2.0+test", "1.2.0"));
        assert!(!is_newer("nightly", "0.1.0"));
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
