//! Advisory release information only. Never run commands or open URLs from the feed.
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const ROOT: &str = "https://raw.githubusercontent.com/iwonderdesigns/plunder/updates";
const LIMIT: u64 = 16384;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    schema_version: u32,
    channel: String,
    version: String,
    #[serde(rename = "minimumMacOS")]
    minimum_macos: Option<String>,
}

fn channel() -> &'static str {
    if INSTALLED.starts_with("0.") {
        "preview"
    } else {
        "stable"
    }
}

fn valid(release: &Release, expected: &str) -> bool {
    release.schema_version == 1
        && release.channel == expected
        && Version::parse(&release.version).is_ok_and(|v| {
            v.pre.is_empty() && v.build.is_empty() && (v.major == 0) == (expected == "preview")
        })
        && release.minimum_macos.as_ref().is_none_or(|minimum| {
            minimum.len() <= 16 && minimum.split('.').all(|s| s.parse::<u16>().is_ok())
        })
}

#[derive(Serialize, Deserialize)]
struct Cache {
    checked: u64,
    release: Release,
}

fn cache_path() -> Option<PathBuf> {
    let base = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())?;
    let dir = if cfg!(target_os = "macos") {
        "Library/Caches"
    } else {
        ".cache"
    };
    Some(
        base.join(dir)
            .join("plunder")
            .join(format!("{}.json", channel())),
    )
}

fn cached() -> Option<Cache> {
    let path = cache_path()?;
    if fs::metadata(&path).ok()?.len() > LIMIT {
        return None;
    }
    let data: Cache = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    valid(&data.release, channel()).then_some(data)
}

// Before the first catalog promotion, check GitHub Releases directly.
// GitHub's latest endpoint omits every preview, so inspect published tags.
fn github(bytes: &[u8], expected: &str) -> io::Result<Release> {
    #[derive(Deserialize)]
    struct Tag {
        tag_name: String,
        draft: bool,
        prerelease: bool,
    }
    let tags: Vec<Tag> = serde_json::from_slice(bytes)?;
    tags.into_iter()
        .filter(|t| !t.draft && t.prerelease == (expected == "preview"))
        .filter_map(|t| {
            let version = t.tag_name.strip_prefix('v')?;
            let item = Release {
                schema_version: 1,
                channel: expected.into(),
                version: version.into(),
                minimum_macos: None,
            };
            valid(&item, expected).then_some((Version::parse(version).ok()?, item))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, r)| r)
        .ok_or_else(|| io::Error::other("no release on this channel"))
}

fn fetch() -> io::Result<Release> {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(12)))
            .max_redirects(0)
            .build(),
    );
    let response = agent.get(format!("{ROOT}/{}.json", channel())).call();
    if matches!(response, Err(ureq::Error::StatusCode(404))) {
        let bytes = agent
            .get("https://api.github.com/repos/iwonderdesigns/plunder/releases?per_page=30")
            .header("User-Agent", "Plunder-update-check")
            .call()
            .map_err(|_| io::Error::other("could not reach GitHub Releases"))?
            .body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_to_vec()
            .map_err(io::Error::other)?;
        return github(&bytes, channel());
    }
    let bytes = response
        .map_err(|_| io::Error::other("could not reach the update feed"))?
        .body_mut()
        .with_config()
        .limit(LIMIT)
        .read_to_vec()
        .map_err(io::Error::other)?;
    let item: Release = serde_json::from_slice(&bytes)?;
    if item.minimum_macos.is_none() || !valid(&item, channel()) {
        return Err(io::Error::other("invalid update feed"));
    }
    Ok(item)
}

fn source() -> &'static str {
    if cfg!(target_os = "macos")
        && env::current_exe().is_ok_and(|p| {
            p.parent().is_some_and(|d| {
                d.ends_with("Plunder.app/Contents/MacOS")
                    && d.join("../Frameworks/Sparkle.framework").is_dir()
            })
        })
    {
        "sparkle"
    } else if cfg!(target_os = "linux")
        && env::current_exe().is_ok_and(|p| p.parent() == Some(std::path::Path::new("/usr/bin")))
        && std::path::Path::new("/usr/share/plunder/pacman").is_file()
    {
        "pacman"
    } else {
        "manual"
    }
}

pub enum Mode {
    Status,
    Check,
    Scheduled,
}

fn due(checked: u64, now: u64) -> bool {
    now.checked_sub(checked).is_none_or(|age| age >= 86400)
}

pub fn status(mode: Mode) -> io::Result<serde_json::Value> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut data = cached();
    if matches!(mode, Mode::Check)
        || (matches!(mode, Mode::Scheduled) && data.as_ref().is_none_or(|c| due(c.checked, now)))
    {
        let entry = Cache {
            checked: now,
            release: fetch()?,
        };
        // A read-only home must not prevent an explicit check.
        if let Some(path) = cache_path() {
            let temp = path.with_extension(format!("{}.tmp", std::process::id()));
            if fs::create_dir_all(path.parent().unwrap()).is_ok()
                && fs::write(&temp, serde_json::to_vec(&entry)?).is_ok()
            {
                let _ = fs::rename(temp, path);
            }
        }
        data = Some(entry);
    }
    let mut result =
        serde_json::json!({"installed":INSTALLED,"channel":channel(),"source":source()});
    if let Some(Cache { checked, release }) = data {
        let newer = Version::parse(&release.version).unwrap() > Version::parse(INSTALLED).unwrap();
        result["checked"] = checked.into();
        result["available"] = newer.into();
        result["releaseUrl"] = format!(
            "https://github.com/iwonderdesigns/plunder/releases/tag/v{}",
            release.version
        )
        .into();
        result["latest"] = release.version.into();
        result["minimumMacOS"] = serde_json::json!(release.minimum_macos);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolate_channels_and_only_accept_release_tags() {
        let mut r = Release {
            schema_version: 1,
            channel: "preview".into(),
            version: "0.10.0".into(),
            minimum_macos: Some("26.0".into()),
        };
        assert!(valid(&r, "preview"));
        assert!(!valid(&r, "stable"));
        for tag in ["1.0.0", "0.4.0-beta", "0.4.0+foo", "0.4.0/../bad"] {
            r.version = tag.into();
            assert!(!valid(&r, "preview"));
        }
        r.channel = "stable".into();
        r.version = "1.0.0".into();
        assert!(valid(&r, "stable"));
    }
    #[test]
    fn github_prereleases_are_ordered_numerically() {
        let tags = br#"[
          {"tag_name":"v0.9.0","draft":false,"prerelease":true},
          {"tag_name":"v0.10.0","draft":false,"prerelease":true},
          {"tag_name":"v0.11.0","draft":true,"prerelease":true},
          {"tag_name":"v1.0.0","draft":false,"prerelease":false}
        ]"#;
        assert_eq!(github(tags, "preview").unwrap().version, "0.10.0");
        assert_eq!(github(tags, "stable").unwrap().version, "1.0.0");
    }
    #[test]
    fn daily_and_after_clock_reset() {
        assert!(!due(100, 86499));
        assert!(due(100, 86500));
        assert!(due(100, 99));
    }
}
