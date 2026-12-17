//! GitHub 链接国内加速镜像：候选项、URL 重写与自动网络测速。

use serde::Serialize;
use std::time::{Duration, Instant};

use crate::session::GateError;

#[derive(Clone, Copy)]
pub struct GithubMirror {
    pub id: &'static str,
    pub name: &'static str,
    pub prefix: &'static str,
    pub description: &'static str,
}

pub const MIRRORS: &[GithubMirror] = &[
    GithubMirror {
        id: "direct",
        name: "GitHub 直连",
        prefix: "",
        description: "不使用镜像，直连 GitHub（海外或已开代理时）",
    },
    GithubMirror {
        id: "ghfast",
        name: "ghfast.top",
        prefix: "https://ghfast.top/",
        description: "国内 GitHub 文件加速镜像",
    },
    GithubMirror {
        id: "ghproxy",
        name: "gh-proxy.com",
        prefix: "https://gh-proxy.com/",
        description: "国内 GitHub 文件加速镜像",
    },
    GithubMirror {
        id: "ghproxy-net",
        name: "ghproxy.net",
        prefix: "https://ghproxy.net/",
        description: "国内 GitHub 文件加速镜像",
    },
    GithubMirror {
        id: "moeyy",
        name: "github.moeyy.xyz",
        prefix: "https://github.moeyy.xyz/",
        description: "国内 GitHub 文件加速镜像",
    },
    GithubMirror {
        id: "ghproxy-cc",
        name: "ghproxy.cc",
        prefix: "https://ghproxy.cc/",
        description: "国内 GitHub 文件加速镜像",
    },
    GithubMirror {
        id: "hk-ghproxy",
        name: "hk.gh-proxy.com",
        prefix: "https://hk.gh-proxy.com/",
        description: "国内 GitHub 文件加速镜像",
    },
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubMirrorInfo {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorProbeResult {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub detail: String,
}

pub fn list() -> Vec<GithubMirrorInfo> {
    MIRRORS
        .iter()
        .map(|m| GithubMirrorInfo {
            id: m.id.to_string(),
            name: m.name.to_string(),
            description: m.description.to_string(),
        })
        .collect()
}

pub fn find(id: &str) -> Option<&'static GithubMirror> {
    MIRRORS.iter().find(|m| m.id == id)
}

pub fn build_url(mirror: &GithubMirror, original: &str) -> String {
    if mirror.prefix.is_empty() {
        original.to_string()
    } else {
        format!("{}{}", mirror.prefix, original)
    }
}

fn probe_one(mirror: &'static GithubMirror, url: &str) -> MirrorProbeResult {
    let target = build_url(mirror, url);
    let tmp = std::env::temp_dir().join(format!(
        "snowmod_mirror_probe_{}_{}.tmp",
        std::process::id(),
        mirror.id
    ));
    let mut cmd = crate::guardrails::new_command(&crate::guardrails::curl_path());
    cmd.args([
        "-sS",
        "-L",
        "--connect-timeout",
        "2",
        "--max-time",
        "5",
        "-r",
        "0-0",
        "-o",
    ])
    .arg(&tmp)
    .arg("-w")
    .arg("%{http_code}")
    .arg(&target);
    let started = Instant::now();
    let out = crate::guardrails::run_with_timeout(cmd, Duration::from_secs(7));
    let _ = std::fs::remove_file(&tmp);
    match out {
        Ok(out) => {
            let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let ok = out.status.success() && (code == "200" || code == "206");
            let detail = if ok {
                format!("HTTP {}", code)
            } else if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if err.is_empty() {
                    format!("curl 退出码 {:?}", out.status.code())
                } else {
                    err
                }
            } else {
                format!("HTTP {}", code)
            };
            MirrorProbeResult {
                id: mirror.id.to_string(),
                name: mirror.name.to_string(),
                ok,
                latency_ms: started.elapsed().as_millis() as u64,
                detail,
            }
        }
        Err(e) => MirrorProbeResult {
            id: mirror.id.to_string(),
            name: mirror.name.to_string(),
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            detail: e,
        },
    }
}

/// 并发测速所有镜像（包括直连），按是否可用 + 延迟排序（可用优先，延迟低在前）。
pub fn probe(url: &str) -> Vec<MirrorProbeResult> {
    let mut out: Vec<MirrorProbeResult> = std::thread::scope(|scope| {
        let handles: Vec<_> = MIRRORS
            .iter()
            .map(|m| scope.spawn(move || probe_one(m, url)))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join().unwrap_or_else(|_| MirrorProbeResult {
                    id: "unknown".to_string(),
                    name: "unknown".to_string(),
                    ok: false,
                    latency_ms: u64::MAX,
                    detail: "测速线程异常".to_string(),
                })
            })
            .collect()
    });
    out.sort_by(|a, b| b.ok.cmp(&a.ok).then(a.latency_ms.cmp(&b.latency_ms)));
    out
}

/// auto 或空 -> 现场测速选最优（全失败则退回直连）；其余按 id 选指定镜像。
pub fn resolve(mode: Option<&str>, url: &str) -> Result<&'static GithubMirror, GateError> {
    let mode = mode.unwrap_or("auto");
    if mode.is_empty() || mode.eq_ignore_ascii_case("auto") {
        let results = probe(url);
        if let Some(r) = results.iter().find(|r| r.ok) {
            if let Some(m) = find(&r.id) {
                return Ok(m);
            }
        }
        return Ok(&MIRRORS[0]);
    }
    find(mode).ok_or_else(|| GateError::new("mirror_unknown", "未知的 GitHub 下载加速线路"))
}

#[tauri::command]
pub fn get_github_mirrors() -> Vec<GithubMirrorInfo> {
    list()
}

#[tauri::command]
pub async fn probe_github_mirrors(app: tauri::AppHandle, url: String) -> Vec<MirrorProbeResult> {
    crate::guardrails::emit_operation_progress(
        &app,
        "mirror",
        "GitHub 线路测速",
        1,
        2,
        None,
        "1/2 正在并发测速所有 GitHub 下载线路…",
    );
    let result = tauri::async_runtime::spawn_blocking(move || probe(&url))
        .await
        .unwrap_or_default();
    crate::guardrails::emit_operation_progress(
        &app,
        "mirror",
        "GitHub 线路测速",
        2,
        2,
        Some(100),
        "2/2 GitHub 下载线路测速完成",
    );
    result
}
