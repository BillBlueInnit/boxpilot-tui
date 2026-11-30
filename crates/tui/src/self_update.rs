//! Checks GitHub Releases of `BillBlueInnit/boxpilot-tui` and updates `boxpilot-tui` in place.

use std::io::Read as _;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

pub const REPO: &str = "BillBlueInnit/boxpilot-tui";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct TuiRelease {
    pub version: String,
    pub asset_url: Option<String>,
}

pub fn platform_suffix() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x64.tar.gz",
        ("linux", "aarch64") => "linux-arm64.tar.gz",
        ("freebsd", "x86_64") => "freebsd-x64.tar.gz",
        ("freebsd", "aarch64") => "freebsd-arm64.tar.gz",
        _ => return None,
    })
}

fn build_client(proxy_port: Option<u16>) -> Result<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        .user_agent(format!("boxpilot-tui/{CURRENT}"))
        .timeout(Duration::from_secs(60));
    if let Some(port) = proxy_port {
        b = b.proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{port}"))?);
    } else {
        b = b.no_proxy();
    }
    Ok(b.build()?)
}

pub async fn check_latest(proxy_port: Option<u16>, mirror: &str) -> Result<Option<TuiRelease>> {
    let routes = match proxy_port {
        Some(p) => vec![Some(p), None],
        None => vec![None],
    };
    let mut last_err = None;
    for route in routes {
        let Ok(client) = build_client(route) else { continue };
        match client
            .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
            .header("accept", "application/vnd.github+json")
            .send()
            .await
        {
            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => return Ok(None),
            Ok(resp) => match resp.error_for_status() {
                Ok(ok) => {
                    let v: Value = ok.json().await?;
                    let Some(tag) = v.get("tag_name").and_then(Value::as_str) else {
                        return Ok(None);
                    };
                    let version = tag.trim_start_matches(['v', 'V']).to_string();
                    let suffix = platform_suffix();
                    let found = v.get("assets").and_then(Value::as_array).and_then(|arr| {
                        arr.iter().find_map(|a| {
                            let name = a.get("name")?.as_str()?;
                            if !suffix.is_some_and(|s| name.ends_with(s)) {
                                return None;
                            }
                            let raw_url = a.get("browser_download_url")?.as_str()?;
                            let url = if mirror.trim().is_empty() {
                                raw_url.to_string()
                            } else {
                                format!("{}{raw_url}", mirror.trim())
                            };
                            Some((name.to_string(), url))
                        })
                    });
                    return Ok(Some(TuiRelease {
                        version,
                        asset_url: found.map(|(_, u)| u),
                    }));
                }
                Err(e) => last_err = Some(e.into()),
            },
            Err(e) => last_err = Some(e.into()),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("update check failed")))
}

pub fn is_newer(latest: &str) -> bool {
    boxpilot_core::update::is_newer(latest, CURRENT)
}

pub async fn download_and_install(release: &TuiRelease, proxy_port: Option<u16>) -> Result<PathBuf> {
    let url = release
        .asset_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("no binary asset published for this platform"))?;
    let client = build_client(proxy_port)?;
    let bytes = client
        .get(url)
        .timeout(Duration::from_secs(300))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let bin = extract_tar_gz(&bytes)?;
    install_in_place(&bin)
}

fn extract_tar_gz(archive: &[u8]) -> Result<Vec<u8>> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries().context("open update archive")? {
        let mut entry = entry?;
        if entry.header().entry_type().is_file() {
            let path = entry.path()?.to_string_lossy().into_owned();
            if path.rsplit(['/', '\\']).next() == Some("boxpilot-tui") {
                let mut out = Vec::new();
                entry.read_to_end(&mut out)?;
                return Ok(out);
            }
        }
    }
    bail!("boxpilot-tui binary not found in release archive")
}

fn install_in_place(binary: &[u8]) -> Result<PathBuf> {
    if binary.len() < 1024 {
        bail!("downloaded binary is unexpectedly small");
    }
    let exe = std::env::current_exe().context("locate running executable")?;
    let tmp = exe.with_extension("new");
    std::fs::write(&tmp, binary).with_context(|| format!("write {}", tmp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&tmp, &exe).with_context(|| format!("replace {}", exe.display()))?;
    Ok(exe)
}
