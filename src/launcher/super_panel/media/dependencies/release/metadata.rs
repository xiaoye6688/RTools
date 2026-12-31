//! 仓库、文件名与解包规则绑定到目标平台。只从 GitHub 的元数据取版本、长度和摘要。

use super::{INVALID, MAX_DOWNLOAD, Release, Tool, http};
use rtools_i18n::tr;
use serde::Deserialize;

#[derive(Clone, Copy, Debug)]
pub(super) enum Source {
    Yt(&'static str),
    Gyan,
    Builds,
    Darwin(&'static str),
}

impl Source {
    pub(super) fn native(tool: Tool) -> Result<Self, String> {
        Ok(match (tool, std::env::consts::OS, std::env::consts::ARCH) {
            (Tool::YtDlp, "windows", "x86_64") => Self::Yt("yt-dlp.exe"),
            (Tool::YtDlp, "windows", "aarch64") => Self::Yt("yt-dlp_arm64.exe"),
            (Tool::YtDlp, "macos", "x86_64" | "aarch64") => Self::Yt("yt-dlp_macos"),
            (Tool::Ffmpeg, "windows", "x86_64") => Self::Gyan,
            (Tool::Ffmpeg, "windows", "aarch64") => Self::Builds,
            (Tool::Ffmpeg, "macos", "x86_64") => Self::Darwin("ffmpeg-darwin-x64"),
            (Tool::Ffmpeg, "macos", "aarch64") => Self::Darwin("ffmpeg-darwin-arm64"),
            _ => return Err(tr("当前平台暂无可下载的工具版本").into()),
        })
    }

    fn repo(self) -> &'static str {
        match self {
            Self::Yt(_) => "yt-dlp/yt-dlp",
            Self::Gyan => "GyanD/codexffmpeg",
            Self::Builds => "FFmpeg-Builds/FFmpeg-Builds",
            Self::Darwin(_) => "eugeneware/ffmpeg-static",
        }
    }

    pub(super) fn check(self) -> Result<Release, String> {
        let repo = self.repo();
        let api = format!("https://api.github.com/repos/{repo}/releases/latest");
        match http::text(&api) {
            Ok(json) => self.parse_api(&json),
            Err(_) => self.check_page(),
        }
    }

    fn parse_api(self, json: &str) -> Result<Release, String> {
        let manifest: Manifest = serde_json::from_str(json).map_err(|_| tr(INVALID))?;
        if manifest.prerelease || manifest.draft {
            return Err(tr(INVALID).into());
        }
        let release = self.select(&manifest.tag_name, &manifest.assets)?;
        if release.size == 0 {
            return Err(tr(INVALID).into());
        }
        Ok(release)
    }

    fn check_page(self) -> Result<Release, String> {
        let repo = self.repo();
        let tag = http::tag(repo)?;
        validate_tag(&tag)?;
        let url = format!("https://github.com/{repo}/releases/expanded_assets/{tag}");
        self.select(&tag, &page_assets(&http::text(&url)?))
    }

    fn select(self, tag: &str, assets: &[Asset]) -> Result<Release, String> {
        validate_tag(tag)?;
        let name = match self {
            Self::Yt(name) | Self::Darwin(name) => name.to_owned(),
            Self::Gyan => format!("ffmpeg-{tag}-essentials_build.zip"),
            Self::Builds => assets
                .iter()
                .filter_map(|a| branch(&a.name).map(|v| (v, &a.name)))
                .max_by_key(|(v, _)| *v)
                .ok_or_else(|| tr(INVALID))?
                .1
                .to_owned(),
        };
        let mut matches = assets.iter().filter(|a| a.name == name);
        let asset = matches.next().ok_or_else(|| tr(INVALID))?;
        let url = format!(
            "https://github.com/{}/releases/download/{tag}/{name}",
            self.repo()
        );
        if matches.next().is_some()
            || asset.browser_download_url != url
            || asset.size > MAX_DOWNLOAD
        {
            return Err(tr(INVALID).into());
        }
        let digest = asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| tr(INVALID))?
            .to_ascii_lowercase();
        let version = match branch(&name) {
            // 此仓库滚动更新 latest，保留构建指纹以识别同一稳定分支的新补丁。
            Some((major, minor)) => format!("{major}.{minor}-{}", &digest[..10]),
            None => tag.to_owned(),
        };
        let tool = if matches!(self, Self::Yt(_)) {
            Tool::YtDlp
        } else {
            Tool::Ffmpeg
        };
        let entry = name
            .strip_suffix(".zip")
            .map(|root| format!("{root}/bin/ffmpeg.exe"));
        Ok(Release {
            tool,
            version,
            size: asset.size,
            url,
            digest,
            entry,
        })
    }
}

fn validate_tag(tag: &str) -> Result<(), String> {
    if tag.is_empty()
        || tag.len() > 64
        || tag.starts_with('.')
        || tag.contains("..")
        || !tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        return Err(tr(INVALID).into());
    }
    Ok(())
}

// 只取编号稳定分支，排除 master 和需要 DLL 的 shared 版本。
fn branch(name: &str) -> Option<(u16, u16)> {
    let (ver, repeated) = name
        .strip_prefix("ffmpeg-n")?
        .strip_suffix(".zip")?
        .split_once("-latest-winarm64-gpl-")?;
    if ver != repeated || !ver.bytes().all(|b| b == b'.' || b.is_ascii_digit()) {
        return None;
    }
    let (major, minor) = ver.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

#[derive(Deserialize)]
struct Manifest {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

// API 限流时，只读取发布资产列表的同一行，避免把其他文件的摘要配对给当前文件。
fn page_assets(html: &str) -> Vec<Asset> {
    html.split("</li>")
        .filter_map(|row| {
            let href = row.split_once("href=\"/")?.1.split_once('"')?.0;
            let name = href.rsplit_once('/')?.1;
            let digest = row.split_once(">sha256:")?.1.split_once('<')?.0;
            Some(Asset {
                name: name.into(),
                browser_download_url: format!("https://github.com/{href}"),
                size: 0,
                digest: Some(format!("sha256:{digest}")),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_requires_exact_source_and_digest() {
        let yt = Source::Yt("yt-dlp_macos");
        let mut json = serde_json::json!({
            "tag_name": "2026.12.12", "draft": false, "prerelease": false,
            "assets": [{
                "name": "yt-dlp_macos", "size": 123,
                "browser_download_url": "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_macos",
                "digest": format!("sha256:{}", "e".repeat(64)),
            }]
        });
        let valid = json.to_string();
        assert_eq!(yt.parse_api(&valid).unwrap().size, 123);
        for invalid in [
            valid.replace("github.com", "github.com.invalid"),
            valid.replace("sha256:", "sha1:"),
            valid.replace("2026.12.12", "../escape"),
            valid.replace("123", "0"),
            valid.replace("false", "true"),
        ] {
            assert!(yt.parse_api(&invalid).is_err());
        }
        json["assets"][0]["digest"] = serde_json::Value::Null;
        assert!(yt.parse_api(&json.to_string()).is_err());
    }

    #[test]
    fn fallback_selects_numeric_stable_branch_and_its_own_digest() {
        let mut html = String::new();
        for (name, ch) in [
            ("ffmpeg-n9.1-latest-winarm64-gpl-9.1.zip", 'a'),
            ("ffmpeg-n10.1-latest-winarm64-gpl-10.1.zip", 'b'),
            ("ffmpeg-master-latest-winarm64-gpl.zip", 'c'),
            ("ffmpeg-n11.1-latest-winarm64-gpl-shared-11.1.zip", 'd'),
        ] {
            let digest = ch.to_string().repeat(64);
            let repo = Source::Builds.repo();
            html.push_str(&format!(
                r#"<li><a href="/{repo}/releases/download/latest/{name}"></a><span>sha256:{digest}</span></li>"#
            ));
        }
        let release = Source::Builds
            .select("latest", &page_assets(&html))
            .unwrap();
        assert_eq!(release.version, "10.1-bbbbbbbbbb");
        assert_eq!(
            release.entry.unwrap(),
            "ffmpeg-n10.1-latest-winarm64-gpl-10.1/bin/ffmpeg.exe"
        );
        let repeated = html.repeat(2);
        assert!(
            Source::Builds
                .select("latest", &page_assets(&repeated))
                .is_err()
        );
    }

    #[test]
    #[ignore = "访问 GitHub 发布信息，不下载或执行程序"]
    fn live_release_assets_match_page() {
        for source in [
            Source::Gyan,
            Source::Builds,
            Source::Darwin("ffmpeg-darwin-arm64"),
            Source::Darwin("ffmpeg-darwin-x64"),
            Source::Yt("yt-dlp.exe"),
            Source::Yt("yt-dlp_arm64.exe"),
            Source::Yt("yt-dlp_macos"),
        ] {
            let api = source
                .check()
                .unwrap_or_else(|e| panic!("{source:?} API: {e}"));
            let page = source
                .check_page()
                .unwrap_or_else(|e| panic!("{source:?} page: {e}"));
            assert_eq!(api.url, page.url);
            assert_eq!(api.digest, page.digest);
        }
    }
}
