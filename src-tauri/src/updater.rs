use crate::models::{ReleaseNoteItem, UpdateCheckResult};
use serde::Deserialize;
use std::cmp::Ordering;
use std::process::Command;
use std::time::Duration;

pub const GITHUB_RELEASES_PAGE: &str = "https://github.com/bryce1lwq/log-pilot/releases";
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/bryce1lwq/log-pilot/releases?per_page=8";

#[derive(Debug, Deserialize)]
struct GitHubReleaseDto {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSemver {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Vec<String>,
}

fn normalize_version_str(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['v', 'V'])
        .trim()
        .to_string()
}

fn parse_semver(raw: &str) -> Option<ParsedSemver> {
    let cleaned = normalize_version_str(raw);
    if cleaned.is_empty() {
        return None;
    }
    let without_build = cleaned.split('+').next().unwrap_or(&cleaned);
    let mut parts_iter = without_build.splitn(2, '-');
    let core_str = parts_iter.next()?.trim();
    let pre_str = parts_iter.next().map(|s| s.trim()).filter(|s| !s.is_empty());

    let core_nums: Vec<u64> = core_str
        .split('.')
        .map(|seg| seg.trim().parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;

    if core_nums.is_empty() || core_nums.len() > 3 {
        return None;
    }

    let major = core_nums[0];
    let minor = *core_nums.get(1).unwrap_or(&0);
    let patch = *core_nums.get(2).unwrap_or(&0);

    let prerelease = pre_str
        .map(|s| {
            s.split('.')
                .map(|seg| seg.trim().to_string())
                .filter(|seg| !seg.is_empty())
                .collect()
        })
        .unwrap_or_default();

    Some(ParsedSemver {
        major,
        minor,
        patch,
        prerelease,
    })
}

fn compare_prerelease_ident(a: &str, b: &str) -> Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

pub fn compare_semver(a: &str, b: &str) -> Ordering {
    match (parse_semver(a), parse_semver(b)) {
        (Some(va), Some(vb)) => {
            let core_ord = (va.major, va.minor, va.patch).cmp(&(vb.major, vb.minor, vb.patch));
            if core_ord != Ordering::Equal {
                return core_ord;
            }
            match (va.prerelease.is_empty(), vb.prerelease.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (ia, ib) in va.prerelease.iter().zip(vb.prerelease.iter()) {
                        let ord = compare_prerelease_ident(ia, ib);
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                    va.prerelease.len().cmp(&vb.prerelease.len())
                }
            }
        }
        _ => normalize_version_str(a).cmp(&normalize_version_str(b)),
    }
}

pub fn validate_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("链接地址不能为空".to_string());
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("仅支持打开 http:// 或 https:// 链接".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("链接地址包含非法空白或控制字符".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn open_external_url(raw: &str) -> Result<(), String> {
    let url = validate_external_url(raw)?;

    #[cfg(target_os = "macos")]
    let spawn_result = Command::new("open").arg(&url).spawn();

    #[cfg(target_os = "windows")]
    let spawn_result = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let spawn_result = Command::new("xdg-open").arg(&url).spawn();

    spawn_result
        .map(|_| ())
        .map_err(|e| format!("无法调用系统浏览器打开链接: {e}"))
}

pub fn current_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

pub async fn check_github_updates() -> Result<UpdateCheckResult, String> {
    let current_version = current_app_version();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("初始化网络客户端失败: {e}"))?;

    let resp = client
        .get(GITHUB_RELEASES_API)
        .header("User-Agent", format!("LogPilot/{current_version}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "连接 GitHub 超时，请检查网络或代理设置".to_string()
            } else {
                format!("无法连接 GitHub 检查更新: {e}")
            }
        })?;

    let status = resp.status();
    if status.as_u16() == 404 {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: None,
            has_update: false,
            release_url: GITHUB_RELEASES_PAGE.to_string(),
            published_at: None,
            release_notes: None,
            recent_releases: Vec::new(),
            status_message: "当前仓库暂未发布正式 Release".to_string(),
        });
    }
    if status.as_u16() == 403 {
        return Err("GitHub API 请求频率受限（403），请稍后再试或直接前往仓库查看".to_string());
    }
    if !status.is_success() {
        return Err(format!("GitHub API 返回异常状态码: {status}"));
    }

    let raw_releases: Vec<GitHubReleaseDto> = resp
        .json()
        .await
        .map_err(|e| format!("解析 GitHub Release 数据失败: {e}"))?;

    let recent_releases: Vec<ReleaseNoteItem> = raw_releases
        .into_iter()
        .filter(|r| !r.draft && !r.tag_name.trim().is_empty())
        .map(|r| {
            let tag = r.tag_name.trim().to_string();
            let version = normalize_version_str(&tag);
            let title = r
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&tag)
                .to_string();
            let html_url = if r.html_url.trim().is_empty() {
                GITHUB_RELEASES_PAGE.to_string()
            } else {
                r.html_url.trim().to_string()
            };
            let body = r
                .body
                .unwrap_or_default()
                .replace("\r\n", "\n")
                .trim()
                .to_string();
            let published_at = r.published_at.unwrap_or_default();

            ReleaseNoteItem {
                version,
                tag_name: tag,
                name: title,
                body,
                html_url,
                published_at,
                prerelease: r.prerelease,
            }
        })
        .collect();

    if recent_releases.is_empty() {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: None,
            has_update: false,
            release_url: GITHUB_RELEASES_PAGE.to_string(),
            published_at: None,
            release_notes: None,
            recent_releases: Vec::new(),
            status_message: "当前仓库暂未发布正式 Release".to_string(),
        });
    }

    let target_release = recent_releases
        .iter()
        .find(|r| !r.prerelease)
        .unwrap_or(&recent_releases[0]);

    let has_update =
        compare_semver(&target_release.version, &current_version) == Ordering::Greater;

    let status_message = if has_update {
        format!("检测到新版本：{}", target_release.version)
    } else {
        format!("当前已是最新版本（v{current_version}）")
    };

    Ok(UpdateCheckResult {
        current_version,
        latest_version: Some(target_release.version.clone()),
        has_update,
        release_url: target_release.html_url.clone(),
        published_at: if target_release.published_at.is_empty() {
            None
        } else {
            Some(target_release.published_at.clone())
        },
        release_notes: if target_release.body.is_empty() {
            None
        } else {
            Some(target_release.body.clone())
        },
        recent_releases,
        status_message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppConfig;

    #[test]
    fn semver_comparison_handles_prefixes_and_prerelease() {
        assert_eq!(compare_semver("v0.1.3", "0.1.2"), Ordering::Greater);
        assert_eq!(compare_semver("0.1.2", "v0.1.2"), Ordering::Equal);
        assert_eq!(compare_semver("0.10.0", "0.2.0"), Ordering::Greater);
        assert_eq!(compare_semver("1.0.0", "1.0.0-rc.1"), Ordering::Greater);
        assert_eq!(compare_semver("1.0.0-beta.2", "1.0.0-beta.10"), Ordering::Less);
        assert_eq!(compare_semver("0.1.1", "0.1.2"), Ordering::Less);
    }

    #[test]
    fn validate_external_url_blocks_unsafe_schemes() {
        assert!(validate_external_url("https://github.com/bryce1lwq/log-pilot").is_ok());
        assert!(validate_external_url("http://localhost:11434").is_ok());
        assert!(validate_external_url("").is_err());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("https://github.com/a b").is_err());
    }

    #[test]
    fn app_config_defaults_auto_check_update_for_legacy_json() {
        let legacy_json = r#"{
            "projectPath": "",
            "ddlPath": "",
            "packagePrefix": "com.bosssoft",
            "apiBaseUrl": "https://api.deepseek.com/v1",
            "apiKey": "",
            "modelName": "deepseek-chat",
            "maxClusters": 50
        }"#;
        let cfg: AppConfig = serde_json::from_str(legacy_json).expect("should parse legacy config");
        assert!(cfg.auto_check_update);
        assert_eq!(cfg.theme, "dark");
    }
}
