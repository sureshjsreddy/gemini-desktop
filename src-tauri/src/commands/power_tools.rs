use crate::commands::headless_ai::{extract_json_value_from_text, run_command_supervised};
use crate::commands::{strip_ansi_and_control_chars, truncate_utf8_with_ellipsis, AppState};
use crate::process_manager::{
    find_binary_by_name, invalidate_cli_path_cache, resolve_app_data_dir, JobAssigner,
    ProcessSupervisor,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tauri::State;

const TOOL_INSTALL_TIMEOUT: Duration = Duration::from_secs(180);
const TOOL_SCAN_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerToolKind {
    AkboCli,
    Gitleaks,
    OsvScanner,
    AstGrep,
    Ripgrep,
}

pub struct PowerToolSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub primary_bin: &'static str,
    pub alt_bins: &'static [&'static str],
    pub description: &'static str,
    pub winget_id: &'static str,
    pub winget_pkg_prefix: &'static str,
    pub github_repo: &'static str,
    pub win_x64_asset_regex: &'static str,
    pub win_arm64_asset_regex: &'static str,
    pub checksum_asset_regex: Option<&'static str>,
    pub is_zip: bool,
    pub manual_cmd: &'static str,
}

impl PowerToolKind {
    pub fn from_id(raw: &str) -> Result<Self, String> {
        match raw.trim().to_lowercase().as_str() {
            "akbo-cli" | "akbo_cli" | "akbo" => Ok(Self::AkboCli),
            "gitleaks" => Ok(Self::Gitleaks),
            "osv-scanner" | "osv_scanner" => Ok(Self::OsvScanner),
            "ast-grep" | "ast_grep" | "sg" => Ok(Self::AstGrep),
            "ripgrep" | "rg" => Ok(Self::Ripgrep),
            other => Err(format!("Unsupported optional tool '{}'.", other)),
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::AkboCli,
            Self::Gitleaks,
            Self::OsvScanner,
            Self::AstGrep,
            Self::Ripgrep,
        ]
    }

    pub fn spec(&self) -> PowerToolSpec {
        match self {
            Self::AkboCli => PowerToolSpec {
                id: "akbo-cli",
                display_name: "AKBO CLI (Code Graph & Invariants)",
                primary_bin: "akbo",
                alt_bins: &[],
                description: "Standalone npm CLI for 0-token workspace harvesting, invariants, pre-commit checks, caller graph, and Dream staging (requires npm; zero plugin files).",
                winget_id: "",
                winget_pkg_prefix: "",
                github_repo: "",
                win_x64_asset_regex: "",
                win_arm64_asset_regex: "",
                checksum_asset_regex: None,
                is_zip: false,
                manual_cmd: "npm install -g akbo-cli@3.7.0",
            },
            Self::Gitleaks => PowerToolSpec {
                id: "gitleaks",
                display_name: "Gitleaks (Secret Scanner)",
                primary_bin: "gitleaks",
                alt_bins: &[],
                description: "Detects API keys, connection strings, and private keys in staged diffs and prompt attachments at 0 AI tokens.",
                winget_id: "Gitleaks.Gitleaks",
                winget_pkg_prefix: "Gitleaks.Gitleaks",
                github_repo: "gitleaks/gitleaks",
                win_x64_asset_regex: "windows_x64\\.zip$",
                win_arm64_asset_regex: "windows_arm64\\.zip$",
                checksum_asset_regex: Some("checksums\\.txt$"),
                is_zip: true,
                manual_cmd: "winget install Gitleaks.Gitleaks",
            },
            Self::OsvScanner => PowerToolSpec {
                id: "osv-scanner",
                display_name: "OSV-Scanner (CVE Audit)",
                primary_bin: "osv-scanner",
                alt_bins: &[],
                description: "Audits lockfiles, Cargo.lock, package-lock.json, and .csproj/packages.config against OSV vulnerability advisories.",
                winget_id: "Google.OSVScanner",
                winget_pkg_prefix: "Google.OSVScanner",
                github_repo: "google/osv-scanner",
                win_x64_asset_regex: "osv-scanner_windows_amd64\\.exe$",
                win_arm64_asset_regex: "osv-scanner_windows_arm64\\.exe$",
                checksum_asset_regex: Some("SHA256SUMS$"),
                is_zip: false,
                manual_cmd: "winget install Google.OSVScanner",
            },
            Self::AstGrep => PowerToolSpec {
                id: "ast-grep",
                display_name: "ast-grep (Structural AST Search)",
                primary_bin: "ast-grep",
                alt_bins: &["sg"],
                description: "AST-level structural code pattern search across C#, TypeScript, Rust, Python, and Go at 0 AI tokens.",
                winget_id: "ast-grep.ast-grep",
                winget_pkg_prefix: "ast-grep.ast-grep",
                github_repo: "ast-grep/ast-grep",
                win_x64_asset_regex: "app-x86_64-pc-windows-msvc\\.zip$",
                win_arm64_asset_regex: "app-aarch64-pc-windows-msvc\\.zip$",
                checksum_asset_regex: None,
                is_zip: true,
                manual_cmd: "winget install ast-grep.ast-grep",
            },
            Self::Ripgrep => PowerToolSpec {
                id: "ripgrep",
                display_name: "ripgrep (Fast Content Search)",
                primary_bin: "rg",
                alt_bins: &[],
                description: "Sub-100ms .gitignore-aware regex content search for instant file lookups and snippet context.",
                winget_id: "BurntSushi.ripgrep.MSVC",
                winget_pkg_prefix: "BurntSushi.ripgrep",
                github_repo: "BurntSushi/ripgrep",
                win_x64_asset_regex: "x86_64-pc-windows-msvc\\.zip$",
                win_arm64_asset_regex: "aarch64-pc-windows-msvc\\.zip$",
                checksum_asset_regex: Some("x86_64-pc-windows-msvc\\.zip\\.sha256$"),
                is_zip: true,
                manual_cmd: "winget install BurntSushi.ripgrep.MSVC",
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerToolStatus {
    pub id: String,
    pub display_name: String,
    pub binary_name: String,
    pub description: String,
    pub installed: bool,
    pub source: String,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub winget_id: String,
    pub github_repo: String,
    pub manual_install_command: String,
    #[serde(default)]
    pub update_available: bool,
    #[serde(default)]
    pub pinned_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerToolInstallResult {
    pub success: bool,
    pub tool_id: String,
    pub method: String,
    pub message: String,
    pub status: PowerToolStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretFinding {
    pub file: String,
    pub line: usize,
    pub rule_id: String,
    pub match_preview: String,
    pub engine: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanReport {
    pub findings: Vec<SecretFinding>,
    pub scanner_used: String,
    pub scanned_files: usize,
}

pub fn local_tools_root_dir() -> PathBuf {
    resolve_app_data_dir().join("tools")
}

fn candidate_exe_names(spec: &PowerToolSpec) -> Vec<String> {
    let mut out = Vec::new();
    let add_name = |name: &str, list: &mut Vec<String>| {
        #[cfg(target_os = "windows")]
        {
            list.push(format!("{}.exe", name));
        }
        #[cfg(not(target_os = "windows"))]
        {
            list.push(name.to_string());
        }
    };
    add_name(spec.primary_bin, &mut out);
    for alt in spec.alt_bins {
        add_name(alt, &mut out);
    }
    out
}

fn find_exe_in_dir_shallow(dir: &Path, exe_names: &[String], depth: usize) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    for exe in exe_names {
        let cand = dir.join(exe);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if depth == 0 {
        return None;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten().take(12) {
            let p = entry.path();
            if p.is_dir() {
                if let Some(found) = find_exe_in_dir_shallow(&p, exe_names, depth - 1) {
                    return Some(found);
                }
            }
        }
    }
    None
}

pub fn locate_power_tool_with_home(
    kind: PowerToolKind,
    local_root: &Path,
    winget_links_dir: Option<&Path>,
    winget_packages_dir: Option<&Path>,
    home_dir: Option<&Path>,
    path_lookup: impl Fn(&str) -> Option<PathBuf>,
) -> Option<(PathBuf, &'static str)> {
    if kind == PowerToolKind::AkboCli {
        // 1. Standalone CLI package (%LOCALAPPDATA%\GeminiDesktop\tools\akbo-cli\) — zero plugin files
        let standalone_cli = local_root
            .join("akbo-cli")
            .join("node_modules")
            .join("akbo-cli")
            .join("dist")
            .join("cli.js");
        if standalone_cli.is_file() {
            return Some((standalone_cli, "local_tools"));
        }
        // 2. Existing AKBO plugin package (if user opted into Antigravity plugin separately)
        if let Some(home) = home_dir {
            let plugin_cli = home
                .join(".gemini")
                .join("config")
                .join("plugins")
                .join("akbo")
                .join("node_modules")
                .join("akbo-cli")
                .join("dist")
                .join("cli.js");
            if plugin_cli.is_file() {
                return Some((plugin_cli, "local_plugin"));
            }
        }
        // 3. Global akbo CLI on PATH
        if let Some(p) = path_lookup("akbo") {
            return Some((p, "path"));
        }
        return None;
    }

    let spec = kind.spec();
    let exe_names = candidate_exe_names(&spec);

    // 1. App-managed local tools directory (%LOCALAPPDATA%\GeminiDesktop\tools\<id>\)
    let tool_dir = local_root.join(spec.id);
    if let Some(p) = find_exe_in_dir_shallow(&tool_dir, &exe_names, 1) {
        return Some((p, "local_tools"));
    }

    // 2. WinGet Links & Packages directories (detected immediately after winget install without PATH restart)
    if let Some(links) = winget_links_dir {
        if let Some(p) = find_exe_in_dir_shallow(links, &exe_names, 0) {
            return Some((p, "winget"));
        }
    }
    if let Some(pkgs) = winget_packages_dir {
        if let Ok(entries) = std::fs::read_dir(pkgs) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !spec.winget_pkg_prefix.is_empty() && name.starts_with(spec.winget_pkg_prefix) {
                    if let Some(p) = find_exe_in_dir_shallow(&entry.path(), &exe_names, 2) {
                        return Some((p, "winget"));
                    }
                }
            }
        }
    }

    // 3. System / User PATH via native Registry + cached lookup (0 subprocess spawns)
    if let Some(p) = path_lookup(spec.primary_bin) {
        return Some((p, "path"));
    }
    for alt in spec.alt_bins {
        if let Some(p) = path_lookup(alt) {
            return Some((p, "path"));
        }
    }

    None
}

#[cfg(test)]
pub fn locate_power_tool_in_roots(
    kind: PowerToolKind,
    local_root: &Path,
    winget_links_dir: Option<&Path>,
    winget_packages_dir: Option<&Path>,
    path_lookup: impl Fn(&str) -> Option<PathBuf>,
) -> Option<(PathBuf, &'static str)> {
    locate_power_tool_with_home(
        kind,
        local_root,
        winget_links_dir,
        winget_packages_dir,
        None,
        path_lookup,
    )
}

pub fn find_power_tool_binary(kind: PowerToolKind) -> Option<(PathBuf, &'static str)> {
    let local_root = local_tools_root_dir();
    #[cfg(target_os = "windows")]
    let (winget_links, winget_pkgs) = std::env::var("LOCALAPPDATA")
        .ok()
        .map(|la| {
            let base = PathBuf::from(la).join("Microsoft").join("WinGet");
            (Some(base.join("Links")), Some(base.join("Packages")))
        })
        .unwrap_or((None, None));
    #[cfg(not(target_os = "windows"))]
    let (winget_links, winget_pkgs): (Option<PathBuf>, Option<PathBuf>) = (None, None);
    let home_dir = crate::commands::headless_ai::resolve_user_home_dir().ok();

    locate_power_tool_with_home(
        kind,
        &local_root,
        winget_links.as_deref(),
        winget_pkgs.as_deref(),
        home_dir.as_deref(),
        find_binary_by_name,
    )
}

fn read_tool_version_fast(bin: &Path) -> Option<String> {
    let mut cmd = ProcessSupervisor::build_cli_command(bin, &["--version"]);
    cmd.current_dir(ProcessSupervisor::fallback_safe_dir());
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = strip_ansi_and_control_chars(&String::from_utf8_lossy(&out.stdout));
    raw.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| truncate_utf8_with_ellipsis(l, 60))
}

pub fn build_power_tool_status(kind: PowerToolKind, probe_version: bool) -> PowerToolStatus {
    let spec = kind.spec();
    let pinned_version = if kind == PowerToolKind::AkboCli {
        Some(crate::commands::plugins::AKBO_CLI_VERSION.to_string())
    } else {
        None
    };
    let found = find_power_tool_binary(kind);
    match found {
        Some((path, source)) => {
            let version = if kind == PowerToolKind::AkboCli {
                let pkg_ver = path
                    .parent()
                    .and_then(|d| d.parent())
                    .and_then(crate::commands::plugins::read_akbo_pkg_version);
                if pkg_ver.is_some() {
                    pkg_ver
                } else if probe_version {
                    read_tool_version_fast(&path)
                } else {
                    None
                }
            } else if probe_version {
                read_tool_version_fast(&path)
            } else {
                None
            };
            let update_available = kind == PowerToolKind::AkboCli
                && source == "local_tools"
                && version
                    .as_deref()
                    .is_some_and(|v| crate::commands::plugins::is_akbo_cli_outdated(v, crate::commands::plugins::AKBO_CLI_VERSION));
            PowerToolStatus {
                id: spec.id.to_string(),
                display_name: spec.display_name.to_string(),
                binary_name: spec.primary_bin.to_string(),
                description: spec.description.to_string(),
                installed: true,
                source: source.to_string(),
                binary_path: Some(path.to_string_lossy().to_string()),
                version,
                winget_id: spec.winget_id.to_string(),
                github_repo: spec.github_repo.to_string(),
                manual_install_command: spec.manual_cmd.to_string(),
                update_available,
                pinned_version,
            }
        }
        None => PowerToolStatus {
            id: spec.id.to_string(),
            display_name: spec.display_name.to_string(),
            binary_name: spec.primary_bin.to_string(),
            description: spec.description.to_string(),
            installed: false,
            source: "missing".to_string(),
            binary_path: None,
            version: None,
            winget_id: spec.winget_id.to_string(),
            github_repo: spec.github_repo.to_string(),
            manual_install_command: spec.manual_cmd.to_string(),
            update_available: false,
            pinned_version,
        },
    }
}

#[tauri::command]
pub async fn list_power_tools_status(
    include_versions: Option<bool>,
) -> Result<Vec<PowerToolStatus>, String> {
    let probe_ver = include_versions.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        Ok(PowerToolKind::all()
            .iter()
            .map(|&kind| build_power_tool_status(kind, probe_ver))
            .collect())
    })
    .await
    .map_err(|e| format!("Failed to inspect optional tools: {}", e))?
}

fn try_winget_install(
    spec: &PowerToolSpec,
    job_assigner: JobAssigner,
) -> Result<Option<String>, String> {
    let Some(winget_bin) = find_binary_by_name("winget") else {
        return Ok(None);
    };

    let mut cmd = ProcessSupervisor::build_cli_command(
        &winget_bin,
        &[
            "install",
            "--id",
            spec.winget_id,
            "-e",
            "--source",
            "winget",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    );
    cmd.current_dir(ProcessSupervisor::fallback_safe_dir());
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let res = run_command_supervised(
        Some(job_assigner),
        cmd,
        None,
        TOOL_INSTALL_TIMEOUT,
        "winget install",
    )?;

    let combined = strip_ansi_and_control_chars(&format!("{}\n{}", res.stdout, res.stderr));
    if res.success {
        return Ok(Some(combined.trim().to_string()));
    }
    Err(combined.trim().to_string())
}

#[cfg(target_os = "windows")]
fn install_from_github_release_verified(
    spec: &PowerToolSpec,
    job_assigner: JobAssigner,
) -> Result<String, String> {
    let dest_dir = local_tools_root_dir().join(spec.id);
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("Failed to create tools directory {:?}: {}", dest_dir, e))?;

    let dest_str = dest_dir.to_string_lossy().replace('\'', "''");
    let exe_target = format!("{}.exe", spec.primary_bin);
    let alt_exe = spec
        .alt_bins
        .first()
        .map(|a| format!("{}.exe", a))
        .unwrap_or_default();
    let checksum_re = spec.checksum_asset_regex.unwrap_or("");

    // PowerShell without -ExecutionPolicy Bypass (EDR compliant per PROD-TERM-001)
    let ps_script = format!(
        r#"$ErrorActionPreference = 'Stop'
[System.Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$destDir = '{dest}'
$apiUrl = 'https://api.github.com/repos/{repo}/releases/latest'
$headers = @{{ 'User-Agent' = 'gemini-desktop' }}
$rel = Invoke-RestMethod -Uri $apiUrl -Headers $headers -TimeoutSec 30
$isArm = ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64')
$assetPattern = if ($isArm) {{ '{arm_re}' }} else {{ '{x64_re}' }}
$asset = $rel.assets | Where-Object {{ $_.name -match $assetPattern }} | Select-Object -First 1
if (-not $asset -and $isArm) {{ $asset = $rel.assets | Where-Object {{ $_.name -match '{x64_re}' }} | Select-Object -First 1 }}
if (-not $asset) {{ throw "No matching Windows release asset found for {id}" }}

$expectedHash = ''
$checksumRe = '{chk_re}'
if ($checksumRe) {{
  $chkAsset = $rel.assets | Where-Object {{ $_.name -match $checksumRe }} | Select-Object -First 1
  if ($chkAsset) {{
    $chkText = (Invoke-WebRequest -Uri $chkAsset.browser_download_url -Headers $headers -UseBasicParsing -TimeoutSec 30).Content
    foreach ($line in ($chkText -split "`r?`n")) {{
      if ($line -match '([a-fA-F0-9]{{64}})') {{
        $hashCandidate = $Matches[1].ToLower()
        if ($line -match [regex]::Escape($asset.name) -or $chkAsset.name -match '\.sha256$') {{
          $expectedHash = $hashCandidate
          break
        }}
      }}
    }}
  }}
}}
if (-not $expectedHash -and $asset.digest -and ($asset.digest -match '^sha256:([a-fA-F0-9]{{64}})$')) {{
  $expectedHash = $Matches[1].ToLower()
}}
if (-not $expectedHash) {{ throw "Refusing unverified download: no SHA256 digest available for $($asset.name)" }}

$dlPath = Join-Path $destDir $asset.name
Invoke-WebRequest -Uri $asset.browser_download_url -Headers $headers -OutFile $dlPath -UseBasicParsing -TimeoutSec 90
$actualHash = (Get-FileHash -LiteralPath $dlPath -Algorithm SHA256).Hash.ToLower()
if ($actualHash -ne $expectedHash) {{
  Remove-Item -LiteralPath $dlPath -Force -ErrorAction SilentlyContinue
  throw "SHA256 verification failed for $($asset.name) (expected $expectedHash, got $actualHash)"
}}

if ({is_zip}) {{
  $stageDir = Join-Path $destDir '_stage'
  if (Test-Path $stageDir) {{ Remove-Item -LiteralPath $stageDir -Recurse -Force }}
  Expand-Archive -LiteralPath $dlPath -DestinationPath $stageDir -Force
  $exeFile = Get-ChildItem -Path $stageDir -Recurse -File | Where-Object {{ $_.Name -eq '{exe}' -or ('{alt}' -ne '' -and $_.Name -eq '{alt}') }} | Select-Object -First 1
  if (-not $exeFile) {{ throw "Expected executable {exe} not found inside archive" }}
  $finalPath = Join-Path $destDir '{exe}'
  Copy-Item -LiteralPath $exeFile.FullName -Destination $finalPath -Force
  Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item -LiteralPath $dlPath -Force -ErrorAction SilentlyContinue
}} else {{
  $finalPath = Join-Path $destDir '{exe}'
  Move-Item -LiteralPath $dlPath -Destination $finalPath -Force
}}
Write-Output "Verified $($asset.name) (sha256:$actualHash) -> $finalPath"
"#,
        dest = dest_str,
        repo = spec.github_repo,
        arm_re = spec.win_arm64_asset_regex,
        x64_re = spec.win_x64_asset_regex,
        id = spec.id,
        chk_re = checksum_re,
        is_zip = if spec.is_zip { "$true" } else { "$false" },
        exe = exe_target,
        alt = alt_exe,
    );

    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &ps_script]);
    cmd.current_dir(&dest_dir);
    crate::process_manager::hide_window(&mut cmd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let res = run_command_supervised(
        Some(job_assigner),
        cmd,
        None,
        TOOL_INSTALL_TIMEOUT,
        "verified github install",
    )?;
    if !res.success {
        let err = strip_ansi_and_control_chars(&res.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Verified GitHub release install failed.".to_string()
        } else {
            err
        });
    }
    Ok(strip_ansi_and_control_chars(&res.stdout).trim().to_string())
}

#[cfg(not(target_os = "windows"))]
fn install_from_github_release_verified(
    spec: &PowerToolSpec,
    _job_assigner: JobAssigner,
) -> Result<String, String> {
    Err(format!(
        "Automatic installation is Windows-only; install {} manually via your package manager.",
        spec.primary_bin
    ))
}

#[tauri::command]
pub async fn install_power_tool(
    state: State<'_, AppState>,
    tool_id: String,
) -> Result<PowerToolInstallResult, String> {
    let kind = PowerToolKind::from_id(&tool_id)?;
    let job_assigner = state.supervisor.job_assigner();

    tokio::task::spawn_blocking(move || {
        let spec = kind.spec();
        if kind == PowerToolKind::AkboCli {
            let current = build_power_tool_status(kind, false);
            if current.installed && !current.update_available {
                return Ok(PowerToolInstallResult {
                    success: true,
                    tool_id: spec.id.to_string(),
                    method: "already_installed".to_string(),
                    message: format!("{} is already installed.", spec.display_name),
                    status: current,
                });
            }
            let standalone_dir = local_tools_root_dir().join("akbo-cli");
            let npm_res = crate::commands::plugins::run_npm_install_akbo_cli(
                &standalone_dir,
                Some(job_assigner),
                "as a standalone CLI tool (no plugin or hook files written)",
            )?;
            let status = build_power_tool_status(kind, false);
            return Ok(PowerToolInstallResult {
                success: npm_res.success && status.installed,
                tool_id: spec.id.to_string(),
                method: if npm_res.success {
                    "npm_standalone".to_string()
                } else {
                    "failed".to_string()
                },
                message: npm_res.message,
                status,
            });
        }

        if find_power_tool_binary(kind).is_some() {
            let status = build_power_tool_status(kind, true);
            return Ok(PowerToolInstallResult {
                success: true,
                tool_id: spec.id.to_string(),
                method: "already_installed".to_string(),
                message: format!("{} is already installed.", spec.display_name),
                status,
            });
        }

        // 1. Winget first (enterprise/IT-friendly signed installs)
        let winget_err = match try_winget_install(&spec, job_assigner) {
            Ok(Some(_msg)) => {
                invalidate_cli_path_cache();
                if find_power_tool_binary(kind).is_some() {
                    let status = build_power_tool_status(kind, true);
                    return Ok(PowerToolInstallResult {
                        success: true,
                        tool_id: spec.id.to_string(),
                        method: "winget".to_string(),
                        message: format!(
                            "Installed {} via Winget ({}).",
                            spec.display_name, spec.winget_id
                        ),
                        status,
                    });
                }
                Some("Winget exited 0 but binary was not found yet.".to_string())
            }
            Ok(None) => Some("winget not available".to_string()),
            Err(e) => Some(e),
        };

        // 2. Verified GitHub Release fallback into %LOCALAPPDATA%\GeminiDesktop\tools\<id>\
        match install_from_github_release_verified(&spec, job_assigner) {
            Ok(msg) => {
                invalidate_cli_path_cache();
                let status = build_power_tool_status(kind, true);
                Ok(PowerToolInstallResult {
                    success: status.installed,
                    tool_id: spec.id.to_string(),
                    method: "github_release_verified".to_string(),
                    message: if msg.is_empty() {
                        format!(
                            "Installed SHA256-verified {} into local tools folder.",
                            spec.display_name
                        )
                    } else {
                        msg
                    },
                    status,
                })
            }
            Err(gh_err) => {
                let status = build_power_tool_status(kind, false);
                let combined_msg = match winget_err {
                    Some(we) if !we.is_empty() => format!(
                        "Winget attempt ({}) and verified download fallback failed: {}",
                        truncate_utf8_with_ellipsis(&we, 140),
                        gh_err
                    ),
                    _ => gh_err,
                };
                Ok(PowerToolInstallResult {
                    success: false,
                    tool_id: spec.id.to_string(),
                    method: "failed".to_string(),
                    message: combined_msg,
                    status,
                })
            }
        }
    })
    .await
    .map_err(|e| format!("Failed to install optional tool: {}", e))?
}

#[tauri::command]
pub async fn uninstall_power_tool(
    state: State<'_, AppState>,
    tool_id: String,
) -> Result<PowerToolInstallResult, String> {
    let kind = PowerToolKind::from_id(&tool_id)?;
    let job_assigner = state.supervisor.job_assigner();

    tokio::task::spawn_blocking(move || {
        let spec = kind.spec();
        let local_dir = local_tools_root_dir().join(spec.id);
        let mut removed_local = false;
        if local_dir.is_dir() {
            std::fs::remove_dir_all(&local_dir)
                .map_err(|e| format!("Failed to remove {:?}: {}", local_dir, e))?;
            removed_local = true;
        }

        let mut removed_winget = false;
        if !removed_local && !spec.winget_id.is_empty() {
            if let Some(winget_bin) = find_binary_by_name("winget") {
                let mut cmd = ProcessSupervisor::build_cli_command(
                    &winget_bin,
                    &[
                        "uninstall",
                        "--id",
                        spec.winget_id,
                        "-e",
                        "--accept-source-agreements",
                        "--disable-interactivity",
                    ],
                );
                cmd.current_dir(ProcessSupervisor::fallback_safe_dir());
                cmd.stdin(Stdio::null());
                cmd.stdout(Stdio::piped());
                cmd.stderr(Stdio::piped());
                if let Ok(res) = run_command_supervised(
                    Some(job_assigner),
                    cmd,
                    None,
                    TOOL_INSTALL_TIMEOUT,
                    "winget uninstall",
                ) {
                    removed_winget = res.success;
                }
            }
        }

        invalidate_cli_path_cache();
        let status = build_power_tool_status(kind, false);
        Ok(PowerToolInstallResult {
            success: !status.installed || removed_local || removed_winget,
            tool_id: spec.id.to_string(),
            method: if removed_local {
                "local_tools".to_string()
            } else if removed_winget {
                "winget".to_string()
            } else {
                "none".to_string()
            },
            message: if !status.installed {
                format!("Uninstalled {}.", spec.display_name)
            } else {
                format!(
                    "{} is still present on system PATH; remove it via your OS package manager.",
                    spec.display_name
                )
            },
            status,
        })
    })
    .await
    .map_err(|e| format!("Failed to uninstall optional tool: {}", e))?
}

fn mask_secret_preview(val: &str) -> String {
    let trimmed = val.trim();
    let count = trimmed.chars().count();
    if count <= 8 {
        return "***".to_string();
    }
    let head: String = trimmed.chars().take(4).collect();
    let tail: String = trimmed
        .chars()
        .rev()
        .take(3)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{}...{}", head, tail)
}

fn is_placeholder_secret(val: &str) -> bool {
    let lower = val.trim().to_lowercase();
    lower.is_empty()
        || lower.starts_with("${")
        || lower.starts_with("{{")
        || lower.contains("changeme")
        || lower.contains("your_")
        || lower.contains("example")
        || lower.contains("placeholder")
        || lower.chars().all(|c| c == 'x' || c == '*' || c == '.')
}

/// Built-in 0-token heuristic secret scanner used as fallback when `gitleaks` is absent.
pub fn scan_text_for_builtin_secrets(
    file_label: &str,
    content: &str,
    is_added_diff_only: bool,
) -> Vec<SecretFinding> {
    let mut findings = Vec::new();
    for (idx, raw_line) in content.lines().enumerate() {
        let line = if is_added_diff_only {
            if let Some(rest) = raw_line.strip_prefix('+') {
                if raw_line.starts_with("+++") {
                    continue;
                }
                rest
            } else {
                continue;
            }
        } else {
            raw_line
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if trimmed.contains("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
            findings.push(SecretFinding {
                file: file_label.to_string(),
                line: idx + 1,
                rule_id: "private-key-header".to_string(),
                match_preview: "-----BEGIN ... PRIVATE KEY-----".to_string(),
                engine: "builtin".to_string(),
            });
            continue;
        }

        for (prefix, rule) in [
            ("AKIA", "aws-access-key"),
            ("ghp_", "github-pat"),
            ("github_pat_", "github-fine-grained-pat"),
            ("AIza", "google-api-key"),
            ("xoxb-", "slack-bot-token"),
            ("xoxp-", "slack-user-token"),
            ("sk-proj-", "openai-project-key"),
        ] {
            if let Some(pos) = trimmed.find(prefix) {
                let token: String = trimmed[pos..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                    .collect();
                if token.len() >= prefix.len() + 12 && !is_placeholder_secret(&token) {
                    findings.push(SecretFinding {
                        file: file_label.to_string(),
                        line: idx + 1,
                        rule_id: rule.to_string(),
                        match_preview: mask_secret_preview(&token),
                        engine: "builtin".to_string(),
                    });
                }
            }
        }

        let lower = trimmed.to_lowercase();
        if (lower.contains("password=") || lower.contains("pwd="))
            && (lower.contains("server=") || lower.contains("data source="))
        {
            for seg in trimmed.split(';') {
                let s_low = seg.trim().to_lowercase();
                if let Some((_, val)) = seg.trim().split_once('=') {
                    if (s_low.starts_with("password=") || s_low.starts_with("pwd="))
                        && val.trim().len() >= 6
                        && !is_placeholder_secret(val)
                    {
                        findings.push(SecretFinding {
                            file: file_label.to_string(),
                            line: idx + 1,
                            rule_id: "connection-string-password".to_string(),
                            match_preview: mask_secret_preview(val),
                            engine: "builtin".to_string(),
                        });
                    }
                }
            }
        }
    }
    findings
}

pub fn parse_gitleaks_json_report(raw_stdout: &str) -> Vec<SecretFinding> {
    let Some(val) = extract_json_value_from_text(raw_stdout) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .take(50)
        .map(|item| {
            let file = item
                .get("File")
                .or_else(|| item.get("file"))
                .and_then(|v| v.as_str())
                .unwrap_or("staged")
                .to_string();
            let line = item
                .get("StartLine")
                .or_else(|| item.get("startLine"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1) as usize;
            let rule_id = item
                .get("RuleID")
                .or_else(|| item.get("ruleID"))
                .and_then(|v| v.as_str())
                .unwrap_or("gitleaks")
                .to_string();
            let secret_val = item
                .get("Secret")
                .or_else(|| item.get("Match"))
                .and_then(|v| v.as_str())
                .unwrap_or("***");
            SecretFinding {
                file,
                line,
                rule_id,
                match_preview: mask_secret_preview(secret_val),
                engine: "gitleaks".to_string(),
            }
        })
        .collect()
}

pub fn run_gitleaks_staged_scan(
    job_assigner: Option<JobAssigner>,
    repo_root: &Path,
) -> Option<Vec<SecretFinding>> {
    let (bin, _) = find_power_tool_binary(PowerToolKind::Gitleaks)?;
    let mut cmd = ProcessSupervisor::build_cli_command(
        &bin,
        &[
            "git",
            "--pre-commit",
            "--staged",
            "--redact",
            "--no-banner",
            "--report-format",
            "json",
            "--report-path",
            "-",
        ],
    );
    cmd.current_dir(repo_root);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let res = run_command_supervised(job_assigner, cmd, None, TOOL_SCAN_TIMEOUT, "gitleaks git")
        .ok()?;
    // gitleaks exits 0 on clean, 1 on leaks found
    if res.status_code == Some(0) {
        return Some(Vec::new());
    }
    if res.status_code == Some(1) {
        return Some(parse_gitleaks_json_report(&res.stdout));
    }
    None
}

#[tauri::command]
pub async fn scan_attachment_secrets(
    state: State<'_, AppState>,
    workspace_path: Option<String>,
    file_paths: Vec<String>,
    inline_snippets: Option<Vec<String>>,
) -> Result<SecretScanReport, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let mut findings = Vec::new();
        let mut scanned_files = 0usize;
        let ws_root = workspace_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_dir());

        let mut use_gitleaks = false;
        if let Some((gl_bin, _)) = find_power_tool_binary(PowerToolKind::Gitleaks) {
            for raw in file_paths.iter().take(15) {
                let path = PathBuf::from(raw.trim());
                let resolved = if path.is_absolute() {
                    path
                } else if let Some(ref ws) = ws_root {
                    ws.join(&path)
                } else {
                    path
                };
                if !resolved.is_file() {
                    continue;
                }
                scanned_files += 1;
                let target_arg = resolved.to_string_lossy().to_string();
                let work_dir = resolved
                    .parent()
                    .filter(|p| p.is_dir())
                    .unwrap_or_else(|| ws_root.as_deref().unwrap_or_else(|| Path::new(".")));
                let mut cmd = ProcessSupervisor::build_cli_command(
                    &gl_bin,
                    &[
                        "dir",
                        &target_arg,
                        "--no-banner",
                        "--redact",
                        "--report-format",
                        "json",
                        "--report-path",
                        "-",
                    ],
                );
                cmd.current_dir(work_dir);
                cmd.stdin(Stdio::null());
                cmd.stdout(Stdio::piped());
                cmd.stderr(Stdio::piped());
                if let Ok(res) = run_command_supervised(
                    Some(job_assigner),
                    cmd,
                    None,
                    Duration::from_secs(10),
                    "gitleaks dir",
                ) {
                    if res.status_code == Some(0) || res.status_code == Some(1) {
                        use_gitleaks = true;
                        findings.extend(parse_gitleaks_json_report(&res.stdout));
                        continue;
                    }
                }
                if let Ok(content) = std::fs::read_to_string(&resolved) {
                    if content.len() <= 512 * 1024 {
                        findings.extend(scan_text_for_builtin_secrets(raw, &content, false));
                    }
                }
            }
        } else {
            for raw in file_paths.iter().take(15) {
                let path = PathBuf::from(raw.trim());
                let resolved = if path.is_absolute() {
                    path
                } else if let Some(ref ws) = ws_root {
                    ws.join(&path)
                } else {
                    path
                };
                if !resolved.is_file() {
                    continue;
                }
                scanned_files += 1;
                if let Ok(content) = std::fs::read_to_string(&resolved) {
                    if content.len() <= 512 * 1024 {
                        findings.extend(scan_text_for_builtin_secrets(raw, &content, false));
                    }
                }
            }
        }

        if let Some(snippets) = inline_snippets {
            for (idx, snip) in snippets.iter().take(10).enumerate() {
                findings.extend(scan_text_for_builtin_secrets(
                    &format!("snippet#{}", idx + 1),
                    snip,
                    false,
                ));
            }
        }

        Ok(SecretScanReport {
            findings,
            scanner_used: if use_gitleaks {
                "gitleaks".to_string()
            } else {
                "builtin".to_string()
            },
            scanned_files,
        })
    })
    .await
    .map_err(|e| format!("Failed to scan attachments for secrets: {}", e))?
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSearchMatch {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSearchReport {
    pub engine: String,
    pub matches: Vec<CodeSearchMatch>,
    pub truncated: bool,
    pub tool_installed: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OsvVulnerabilityItem {
    pub package_name: String,
    pub installed_version: String,
    pub fixed_version: String,
    pub vuln_id: String,
    pub severity: String,
    pub summary: String,
    pub source_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OsvAuditReport {
    pub tool_installed: bool,
    pub findings: Vec<OsvVulnerabilityItem>,
    pub message: String,
    pub ai_upgrade_plan: Option<String>,
    pub engine: Option<String>,
    pub model: Option<String>,
}

fn to_rel_forward_path(raw: &str, ws_root: &Path) -> String {
    let trimmed = raw.trim();
    let p = Path::new(trimmed);
    let clean = if p.is_absolute() {
        p.strip_prefix(ws_root)
            .map(|r| r.to_string_lossy().to_string())
            .unwrap_or_else(|_| trimmed.to_string())
    } else {
        trimmed.to_string()
    };
    clean.replace('\\', "/").trim_start_matches("./").to_string()
}

pub fn parse_ripgrep_json_lines(
    stdout: &str,
    ws_root: &Path,
    max_results: usize,
) -> (Vec<CodeSearchMatch>, bool) {
    let mut matches = Vec::new();
    let mut truncated = false;
    for raw_line in stdout.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        if val.get("type").and_then(|v| v.as_str()) != Some("match") {
            continue;
        }
        if matches.len() >= max_results {
            truncated = true;
            break;
        }
        let Some(data) = val.get("data") else {
            continue;
        };
        let raw_file = data
            .get("path")
            .and_then(|p| p.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let line = data
            .get("line_number")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let column = data
            .get("submatches")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|s| s.get("start"))
            .and_then(|v| v.as_u64())
            .map(|c| c as usize + 1)
            .unwrap_or(1);
        let snippet_raw = data
            .get("lines")
            .and_then(|l| l.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim_end_matches(&['\r', '\n'][..]);
        matches.push(CodeSearchMatch {
            file: to_rel_forward_path(raw_file, ws_root),
            line,
            column,
            snippet: truncate_utf8_with_ellipsis(snippet_raw.trim(), 220),
        });
    }
    (matches, truncated)
}

fn search_workspace_content_builtin(
    ws_root: &Path,
    query: &str,
    max_results: usize,
) -> (Vec<CodeSearchMatch>, bool) {
    let q_lower = query.to_ascii_lowercase();
    let mut matches = Vec::new();
    let mut truncated = false;
    let mut scanned_files = 0usize;
    let mut stack = vec![ws_root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if matches.len() >= max_results || scanned_files >= 3000 {
            truncated = true;
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if matches!(
                    name.as_str(),
                    ".git" | "node_modules" | "target" | "dist" | "build" | ".svelte-kit" | ".akb"
                ) {
                    continue;
                }
                stack.push(path);
            } else if path.is_file() {
                scanned_files += 1;
                if scanned_files > 3000 {
                    truncated = true;
                    break;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.len() > 512 * 1024 {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                if bytes.contains(&0u8) {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                let rel = to_rel_forward_path(&path.to_string_lossy(), ws_root);
                for (idx, line) in text.lines().enumerate() {
                    if let Some(col) = line.to_ascii_lowercase().find(&q_lower) {
                        matches.push(CodeSearchMatch {
                            file: rel.clone(),
                            line: idx + 1,
                            column: col + 1,
                            snippet: truncate_utf8_with_ellipsis(line.trim(), 220),
                        });
                        if matches.len() >= max_results {
                            truncated = true;
                            return (matches, truncated);
                        }
                    }
                }
            }
        }
    }

    (matches, truncated)
}

pub fn parse_ast_grep_json_report(
    stdout: &str,
    ws_root: &Path,
    max_results: usize,
) -> (Vec<CodeSearchMatch>, bool) {
    let mut matches = Vec::new();
    let mut truncated = false;

    let mut push_item = |item: &serde_json::Value| -> bool {
        if matches.len() >= max_results {
            return false;
        }
        let raw_file = item.get("file").and_then(|v| v.as_str()).unwrap_or("");
        if raw_file.is_empty() {
            return true;
        }
        let line = item
            .pointer("/range/start/line")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize + 1)
            .or_else(|| item.get("line").and_then(|v| v.as_u64()).map(|n| n as usize))
            .unwrap_or(1);
        let column = item
            .pointer("/range/start/column")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize + 1)
            .unwrap_or(1);
        let snippet_raw = item
            .get("text")
            .or_else(|| item.get("lines"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("");
        matches.push(CodeSearchMatch {
            file: to_rel_forward_path(raw_file, ws_root),
            line,
            column,
            snippet: truncate_utf8_with_ellipsis(snippet_raw.trim(), 220),
        });
        true
    };

    if let Some(val) = extract_json_value_from_text(stdout) {
        if let Some(arr) = val.as_array() {
            for item in arr {
                if !push_item(item) {
                    truncated = true;
                    break;
                }
            }
            return (matches, truncated);
        }
    }

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if !push_item(&val) {
                truncated = true;
                break;
            }
        }
    }
    (matches, truncated)
}

pub fn parse_osv_scanner_json_report(
    stdout: &str,
    ws_root: &Path,
) -> Vec<OsvVulnerabilityItem> {
    let Some(root) = extract_json_value_from_text(stdout) else {
        return Vec::new();
    };
    let Some(results) = root.get("results").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut dedup = std::collections::HashSet::new();

    for res in results {
        let source_path = res
            .pointer("/source/path")
            .and_then(|v| v.as_str())
            .map(|s| to_rel_forward_path(s, ws_root))
            .unwrap_or_else(|| "lockfile".to_string());
        let Some(packages) = res.get("packages").and_then(|v| v.as_array()) else {
            continue;
        };
        for pkg in packages {
            let pkg_name = pkg
                .pointer("/package/name")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let installed_version = pkg
                .pointer("/package/version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let max_group_severity = pkg
                .get("groups")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
                .and_then(|g| g.get("max_severity"))
                .and_then(|v| v.as_str())
                .unwrap_or("");

            let Some(vulns) = pkg.get("vulnerabilities").and_then(|v| v.as_array()) else {
                continue;
            };
            for vuln in vulns {
                let vuln_id = vuln
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("UNKNOWN")
                    .to_string();
                let key = format!("{}|{}|{}", pkg_name, installed_version, vuln_id);
                if !dedup.insert(key) {
                    continue;
                }
                let mut fixed_version = String::new();
                if let Some(affected) = vuln.get("affected").and_then(|v| v.as_array()) {
                    for aff in affected {
                        let aff_name = aff
                            .pointer("/package/name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        if !aff_name.is_empty() && aff_name != pkg_name {
                            continue;
                        }
                        if let Some(ranges) = aff.get("ranges").and_then(|v| v.as_array()) {
                            for range in ranges {
                                if let Some(events) = range.get("events").and_then(|v| v.as_array()) {
                                    for ev in events {
                                        if let Some(fixed) = ev.get("fixed").and_then(|v| v.as_str()) {
                                            fixed_version = fixed.to_string();
                                            break;
                                        }
                                    }
                                }
                                if !fixed_version.is_empty() {
                                    break;
                                }
                            }
                        }
                        if !fixed_version.is_empty() {
                            break;
                        }
                    }
                }
                let severity = vuln
                    .pointer("/database_specific/severity")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .or((!max_group_severity.is_empty()).then_some(max_group_severity))
                    .unwrap_or("ADVISORY")
                    .to_string();
                let summary_raw = vuln
                    .get("summary")
                    .or_else(|| vuln.get("details"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("No summary available");
                out.push(OsvVulnerabilityItem {
                    package_name: pkg_name.clone(),
                    installed_version: installed_version.clone(),
                    fixed_version,
                    vuln_id,
                    severity,
                    summary: truncate_utf8_with_ellipsis(summary_raw.trim(), 180),
                    source_path: source_path.clone(),
                });
            }
        }
    }
    out
}

#[tauri::command]
pub async fn search_workspace_code_content(
    state: State<'_, AppState>,
    workspace_path: String,
    query: String,
    max_results: Option<usize>,
) -> Result<CodeSearchReport, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let ws_root = PathBuf::from(workspace_path.trim());
        if !ws_root.is_dir() {
            return Err("Workspace directory does not exist.".to_string());
        }
        let q = query.trim().to_string();
        if q.is_empty() {
            return Err("Search query cannot be empty.".to_string());
        }
        let cap = max_results.unwrap_or(80).clamp(1, 200);

        if let Some((rg_bin, _)) = find_power_tool_binary(PowerToolKind::Ripgrep) {
            let mut cmd = ProcessSupervisor::build_cli_command(
                &rg_bin,
                &[
                    "--json",
                    "-i",
                    "-n",
                    "--max-count",
                    "5",
                    "--max-filesize",
                    "1M",
                    "--glob",
                    "!.git",
                    "--glob",
                    "!node_modules",
                    "--glob",
                    "!target",
                    "--glob",
                    "!dist",
                    "--glob",
                    "!build",
                    "--",
                    &q,
                    ".",
                ],
            );
            cmd.current_dir(&ws_root);
            cmd.stdin(Stdio::null());
            cmd.stdout(Stdio::piped());
            cmd.stderr(Stdio::piped());
            if let Ok(exec) = run_command_supervised(
                Some(job_assigner),
                cmd,
                None,
                Duration::from_secs(15),
                "ripgrep search",
            ) {
                if exec.status_code == Some(0) || exec.status_code == Some(1) {
                    let (matches, truncated) = parse_ripgrep_json_lines(&exec.stdout, &ws_root, cap);
                    return Ok(CodeSearchReport {
                        engine: "ripgrep".to_string(),
                        matches,
                        truncated,
                        tool_installed: true,
                        message: None,
                    });
                }
            }
        }

        let (matches, truncated) = search_workspace_content_builtin(&ws_root, &q, cap);
        Ok(CodeSearchReport {
            engine: "builtin".to_string(),
            matches,
            truncated,
            tool_installed: false,
            message: None,
        })
    })
    .await
    .map_err(|e| format!("Code search failed: {}", e))?
}

const AST_GREP_DEFAULT_EXCLUDED_GLOBS: &[&str] =
    &["!*.md", "!*.mdx", "!*.markdown", "!*.MD", "!*.MDX"];

/// Builds the `ast-grep run` CLI argument list.
/// When no explicit `--lang` is provided, excludes Markdown files because
/// tree-sitter Markdown parses underscores inside code patterns (e.g. `foo_bar`)
/// as standalone `_` emphasis tokens, flooding results with `.md` hits.
pub fn build_ast_grep_run_args(pattern: &str, lang: Option<&str>) -> Vec<String> {
    let mut args = vec!["run".to_string(), "--pattern".to_string(), pattern.to_string()];
    let normalized_lang = lang
        .map(|s| s.trim().trim_start_matches('.'))
        .filter(|s| !s.is_empty());
    if let Some(l) = normalized_lang {
        args.push("--lang".to_string());
        args.push(l.to_string());
    } else {
        for glob in AST_GREP_DEFAULT_EXCLUDED_GLOBS {
            args.push("--globs".to_string());
            args.push((*glob).to_string());
        }
    }
    args.push("--json".to_string());
    args.push(".".to_string());
    args
}

/// Formats actionable UI guidance from `ast-grep` stderr warnings or truncation.
pub fn build_ast_grep_notice(
    stderr: &str,
    matches_len: usize,
    truncated: bool,
    cap: usize,
) -> Option<String> {
    if matches_len == 0 {
        let clean_err = strip_ansi_and_control_chars(stderr);
        if clean_err.to_ascii_lowercase().contains("error node") {
            return Some(
                "Pattern could not be parsed cleanly as valid AST syntax. Try a complete expression/identifier (e.g. `log_structured` or `def log_structured($$$): $$$`), or switch to Text (rg) for literal fragments."
                    .to_string(),
            );
        }
        if let Some(warn_line) = clean_err.lines().map(str::trim).find(|line| {
            let lower = line.to_ascii_lowercase();
            lower.starts_with("warning:") || lower.starts_with("error:")
        }) {
            return Some(truncate_utf8_with_ellipsis(warn_line, 240));
        }
        return None;
    }

    if truncated {
        return Some(format!(
            "Showing first {} AST matches (results truncated). Narrow your pattern or set a language filter (e.g. py, ts, rs).",
            cap
        ));
    }

    None
}

#[tauri::command]
pub async fn run_ast_grep_scan(
    state: State<'_, AppState>,
    workspace_path: String,
    pattern: String,
    lang: Option<String>,
    max_results: Option<usize>,
) -> Result<CodeSearchReport, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let ws_root = PathBuf::from(workspace_path.trim());
        if !ws_root.is_dir() {
            return Err("Workspace directory does not exist.".to_string());
        }
        let clean_pat = pattern.trim().to_string();
        if clean_pat.len() < 2 {
            return Err("AST pattern must be at least 2 characters.".to_string());
        }
        let cap = max_results.unwrap_or(80).clamp(1, 200);

        let Some((ast_bin, _)) = find_power_tool_binary(PowerToolKind::AstGrep) else {
            return Ok(CodeSearchReport {
                engine: "ast-grep".to_string(),
                matches: Vec::new(),
                truncated: false,
                tool_installed: false,
                message: Some("ast-grep is not installed. Install it in CLI Setup -> Optional Power Tools to run structural AST pattern searches.".to_string()),
            });
        };

        let args = build_ast_grep_run_args(&clean_pat, lang.as_deref());
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();

        let mut cmd = ProcessSupervisor::build_cli_command(&ast_bin, &arg_refs);
        cmd.current_dir(&ws_root);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let exec = run_command_supervised(
            Some(job_assigner),
            cmd,
            None,
            TOOL_SCAN_TIMEOUT,
            "ast-grep scan",
        )?;

        if !exec.success && exec.stdout.trim().is_empty() {
            return Err(format!(
                "ast-grep failed: {}",
                strip_ansi_and_control_chars(&exec.stderr)
            ));
        }

        let (matches, truncated) = parse_ast_grep_json_report(&exec.stdout, &ws_root, cap);
        let message = build_ast_grep_notice(&exec.stderr, matches.len(), truncated, cap);
        Ok(CodeSearchReport {
            engine: "ast-grep".to_string(),
            matches,
            truncated,
            tool_installed: true,
            message,
        })
    })
    .await
    .map_err(|e| format!("AST-grep search failed: {}", e))?
}

#[tauri::command]
pub async fn audit_workspace_dependencies(
    state: State<'_, AppState>,
    workspace_path: String,
    with_ai_plan: Option<bool>,
) -> Result<OsvAuditReport, String> {
    let want_ai = with_ai_plan == Some(true);
    let ai_cfg = if want_ai {
        Some(crate::commands::headless_ai::prepare_headless_run_config(
            &state.db,
            Some("fast"),
            None,
        )?)
    } else {
        None
    };
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let ws_root = PathBuf::from(workspace_path.trim());
        if !ws_root.is_dir() {
            return Err("Workspace directory does not exist.".to_string());
        }
        let Some((osv_bin, _)) = find_power_tool_binary(PowerToolKind::OsvScanner) else {
            return Ok(OsvAuditReport {
                tool_installed: false,
                findings: Vec::new(),
                message: "osv-scanner is not installed. Install it in CLI Setup -> Optional Power Tools to run offline dependency CVE audits.".to_string(),
                ai_upgrade_plan: None,
                engine: None,
                model: None,
            });
        };

        let mut cmd = ProcessSupervisor::build_cli_command(
            &osv_bin,
            &["scan", "--format", "json", "."],
        );
        cmd.current_dir(&ws_root);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let exec = run_command_supervised(
            Some(job_assigner),
            cmd,
            None,
            Duration::from_secs(60),
            "osv-scanner audit",
        )?;

        let findings = parse_osv_scanner_json_report(&exec.stdout, &ws_root);
        if findings.is_empty() && !exec.success {
            let err_text = strip_ansi_and_control_chars(&exec.stderr);
            if err_text.to_ascii_lowercase().contains("no package sources found")
                || exec.status_code == Some(128)
            {
                return Ok(OsvAuditReport {
                    tool_installed: true,
                    findings: Vec::new(),
                    message: "No supported lockfiles (package-lock.json, Cargo.lock, requirements.txt, etc.) found in workspace.".to_string(),
                    ai_upgrade_plan: None,
                    engine: None,
                    model: None,
                });
            }
            if !err_text.trim().is_empty() && exec.status_code != Some(1) {
                return Err(format!("osv-scanner failed: {}", err_text.trim()));
            }
        }

        let mut ai_upgrade_plan = None;
        let mut engine_out = None;
        let mut model_out = None;
        if let (true, Some(cfg)) = (!findings.is_empty(), ai_cfg) {
            let mut cve_lines = String::new();
            for item in findings.iter().take(25) {
                let fixed = if item.fixed_version.is_empty() {
                    "no fixed release listed"
                } else {
                    item.fixed_version.as_str()
                };
                cve_lines.push_str(&format!(
                    "- {}@{} | {} ({}) -> fixed: {} | file: {}\n",
                    item.package_name, item.installed_version, item.vuln_id, item.severity, fixed, item.source_path
                ));
                if cve_lines.chars().count() >= 3_800 {
                    break;
                }
            }
            let prompt = format!(
                "Produce a concise, prioritized dependency upgrade checklist in a single turn without running any tools.\n\n\
                Vulnerabilities reported by OSV-Scanner ({} total):\n{}\n\n\
                Output crisp Markdown grouped into:\n\
                1. **Immediate Low-Risk Upgrades** (patch/minor fixes with listed fixed versions)\n\
                2. **Careful / Breaking Upgrades** (major bumps or transitive fixes)\n\
                3. **Suggested Verification Commands**\n\
                Keep under 12 bullets and mention ONLY packages listed above.",
                findings.len(),
                cve_lines
            );
            let out = crate::commands::headless_ai::execute_single_turn_headless_prompt(
                cfg,
                Some(job_assigner),
                &ws_root,
                &prompt,
                Duration::from_secs(50),
            )?;
            let plan = crate::commands::headless_ai::unwrap_headless_response_text(&out.exec)?;
            ai_upgrade_plan = Some(plan);
            engine_out = Some(out.engine_id);
            model_out = Some(out.model_used);
        }

        let message = if findings.is_empty() {
            "OSV-Scanner found 0 known vulnerabilities.".to_string()
        } else {
            format!("OSV-Scanner flagged {} vulnerability finding(s).", findings.len())
        };

        Ok(OsvAuditReport {
            tool_installed: true,
            findings,
            message,
            ai_upgrade_plan,
            engine: engine_out,
            model: model_out,
        })
    })
    .await
    .map_err(|e| format!("Dependency audit failed: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_locate_power_tool_prefers_local_then_winget_then_path() {
        let tmp = std::env::temp_dir().join(format!(
            "gemini_power_tools_{}",
            uuid::Uuid::new_v4()
        ));
        let local_root = tmp.join("local");
        let winget_links = tmp.join("winget_links");
        let winget_pkgs = tmp.join("winget_pkgs");
        std::fs::create_dir_all(&local_root).unwrap();
        std::fs::create_dir_all(&winget_links).unwrap();
        std::fs::create_dir_all(&winget_pkgs).unwrap();

        #[cfg(target_os = "windows")]
        let exe_name = "gitleaks.exe";
        #[cfg(not(target_os = "windows"))]
        let exe_name = "gitleaks";

        assert!(locate_power_tool_in_roots(
            PowerToolKind::Gitleaks,
            &local_root,
            Some(&winget_links),
            Some(&winget_pkgs),
            |_| None
        )
        .is_none());

        // WinGet link fallback
        let wg_exe = winget_links.join(exe_name);
        std::fs::write(&wg_exe, "bin").unwrap();
        let found_wg = locate_power_tool_in_roots(
            PowerToolKind::Gitleaks,
            &local_root,
            Some(&winget_links),
            Some(&winget_pkgs),
            |_| None,
        )
        .unwrap();
        assert_eq!(found_wg.1, "winget");

        // Local tools override winget
        let local_tool = local_root.join("gitleaks").join(exe_name);
        std::fs::create_dir_all(local_tool.parent().unwrap()).unwrap();
        std::fs::write(&local_tool, "bin").unwrap();
        let found_local = locate_power_tool_in_roots(
            PowerToolKind::Gitleaks,
            &local_root,
            Some(&winget_links),
            Some(&winget_pkgs),
            |_| None,
        )
        .unwrap();
        assert_eq!(found_local.1, "local_tools");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_builtin_secret_scanner_flags_keys_and_masks_previews() {
        // Split synthetic test tokens at runtime so static secret scanners do not flag fixtures.
        let dummy_google_key = ["AIza", "SyD1234567890", "abcdefghijklmnopqrstuv"].concat();
        let sample = format!(
            "const apiKey = '{dummy_google_key}';\n\
             const placeholder = '${{GEMINI_API_KEY}}';\n\
             Server=db.local;User Id=sa;Password=SuperSecretPass99!;\n"
        );
        let findings = scan_text_for_builtin_secrets("config.ts", &sample, false);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].rule_id, "google-api-key");
        assert!(!findings[0].match_preview.contains("1234567890"));
        assert_eq!(findings[1].rule_id, "connection-string-password");
        assert!(!findings[1].match_preview.contains("SuperSecret"));
    }

    #[test]
    fn test_parse_gitleaks_json_report_extracts_masked_findings() {
        let dummy_pat = ["ghp_", "1234567890", "abcdefghijklmnopqrstuvwxyz"].concat();
        let raw = serde_json::json!([
            {
                "File": ".env.prod",
                "StartLine": 4,
                "RuleID": "generic-api-key",
                "Secret": dummy_pat
            }
        ])
        .to_string();
        let parsed = parse_gitleaks_json_report(&raw);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].file, ".env.prod");
        assert_eq!(parsed[0].line, 4);
        assert_eq!(parsed[0].engine, "gitleaks");
        assert!(!parsed[0].match_preview.contains("1234567890"));
    }

    #[test]
    fn test_parse_ripgrep_ast_grep_and_osv_json_parsers() {
        let ws = Path::new("C:\\repo");
        let rg_ndjson = concat!(
            r#"{"type":"begin","data":{"path":{"text":"src\\main.rs"}}}"#, "\n",
            r#"{"type":"match","data":{"path":{"text":"C:\\repo\\src\\main.rs"},"lines":{"text":"let x = foo();\n"},"line_number":12,"submatches":[{"start":8,"end":11}]}}"#, "\n"
        );
        let (rg_matches, rg_trunc) = parse_ripgrep_json_lines(rg_ndjson, ws, 10);
        assert!(!rg_trunc);
        assert_eq!(rg_matches.len(), 1);
        assert_eq!(rg_matches[0].file, "src/main.rs");
        assert_eq!(rg_matches[0].line, 12);
        assert_eq!(rg_matches[0].column, 9);

        let ast_json = serde_json::json!([
            {
                "file": "C:\\repo\\src\\lib.rs",
                "text": "unsafe { ptr::read(p) }",
                "range": { "start": { "line": 4, "column": 3 } }
            }
        ])
        .to_string();
        let (ast_matches, _) = parse_ast_grep_json_report(&ast_json, ws, 10);
        assert_eq!(ast_matches.len(), 1);
        assert_eq!(ast_matches[0].file, "src/lib.rs");
        assert_eq!(ast_matches[0].line, 5);
        assert_eq!(ast_matches[0].column, 4);

        let osv_json = serde_json::json!({
            "results": [{
                "source": { "path": "C:\\repo\\package-lock.json" },
                "packages": [{
                    "package": { "name": "lodash", "version": "4.17.20" },
                    "vulnerabilities": [{
                        "id": "GHSA-35jh-r3h4-6jhm",
                        "summary": "Command injection",
                        "database_specific": { "severity": "HIGH" },
                        "affected": [{
                            "package": { "name": "lodash" },
                            "ranges": [{ "events": [{ "introduced": "0" }, { "fixed": "4.17.21" }] }]
                        }]
                    }]
                }]
            }]
        })
        .to_string();
        let vulns = parse_osv_scanner_json_report(&osv_json, ws);
        assert_eq!(vulns.len(), 1);
        assert_eq!(vulns[0].package_name, "lodash");
        assert_eq!(vulns[0].fixed_version, "4.17.21");
        assert_eq!(vulns[0].severity, "HIGH");
        assert_eq!(vulns[0].source_path, "package-lock.json");
    }

    #[test]
    fn test_ast_grep_args_and_notice_helpers() {
        let default_args = build_ast_grep_run_args("def log_structured", None);
        assert!(default_args.windows(2).any(|w| w == ["--globs", "!*.md"]));
        assert!(default_args.windows(2).any(|w| w == ["--globs", "!*.mdx"]));
        assert!(default_args.windows(2).any(|w| w == ["--globs", "!*.MD"]));
        assert!(!default_args.iter().any(|a| a == "--lang"));

        let blank_lang_args = build_ast_grep_run_args("def log_structured", Some("   "));
        assert_eq!(blank_lang_args, default_args);

        let dotted_lang_args = build_ast_grep_run_args("def log_structured", Some(" .py "));
        assert!(dotted_lang_args.windows(2).any(|w| w == ["--lang", "py"]));
        assert!(!dotted_lang_args.iter().any(|a| a == "--globs"));

        let explicit_md_args = build_ast_grep_run_args("# $H", Some("markdown"));
        assert!(explicit_md_args
            .windows(2)
            .any(|w| w == ["--lang", "markdown"]));
        assert!(!explicit_md_args.iter().any(|a| a == "--globs"));

        let err_notice = build_ast_grep_notice(
            "Warning: Pattern contains an ERROR node and may cause unexpected results.",
            0,
            false,
            80,
        );
        assert!(err_notice
            .as_deref()
            .is_some_and(|m| m.contains("valid AST syntax")));

        let warn_notice = build_ast_grep_notice("Warning: skipped unreadable file", 0, false, 80);
        assert_eq!(warn_notice.as_deref(), Some("Warning: skipped unreadable file"));

        let trunc_notice = build_ast_grep_notice("", 80, true, 80);
        assert!(trunc_notice
            .as_deref()
            .is_some_and(|m| m.contains("Showing first 80 AST matches")));

        assert_eq!(build_ast_grep_notice("", 5, false, 80), None);
    }

    #[test]
    fn test_akbo_cli_standalone_detection_avoids_requiring_plugin() {
        let tmp = std::env::temp_dir().join(format!(
            "gemini_akbo_standalone_{}",
            uuid::Uuid::new_v4()
        ));
        let local_root = tmp.join("tools");
        let home_dir = tmp.join("home");
        let pkg_dir = local_root
            .join("akbo-cli")
            .join("node_modules")
            .join("akbo-cli");
        std::fs::create_dir_all(pkg_dir.join("dist")).unwrap();
        std::fs::write(pkg_dir.join("dist").join("cli.js"), "// standalone akbo").unwrap();
        std::fs::write(
            pkg_dir.join("package.json"),
            r#"{"name":"akbo-cli","version":"3.7.0"}"#,
        )
        .unwrap();

        let found = locate_power_tool_with_home(
            PowerToolKind::AkboCli,
            &local_root,
            None,
            None,
            Some(&home_dir),
            |_| None,
        )
        .unwrap();
        assert_eq!(found.1, "local_tools");
        assert!(!home_dir.join(".gemini").join("config").join("plugins").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_search_workspace_content_builtin_skips_ignored_and_binary_files() {
        let tmp = std::env::temp_dir().join(format!(
            "gemini_builtin_grep_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(tmp.join("src")).unwrap();
        std::fs::create_dir_all(tmp.join("node_modules")).unwrap();
        std::fs::write(
            tmp.join("src").join("app.ts"),
            "export const token = 'hello';\nconst needleValue = 42;\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules").join("ignored.js"),
            "const needleValue = 'should be skipped';\n",
        )
        .unwrap();
        std::fs::write(tmp.join("src").join("bin.dat"), b"needleValue\x00binary").unwrap();

        let (matches, truncated) = search_workspace_content_builtin(&tmp, "needlevalue", 10);
        assert!(!truncated);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].file, "src/app.ts");
        assert_eq!(matches[0].line, 2);
        assert_eq!(matches[0].column, 7);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
