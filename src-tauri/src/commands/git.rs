use crate::commands::session_diff::{is_binary_content, FileChangeSummary};
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitFileItem {
    pub path: String,
    pub status: String, // "modified" | "added" | "deleted" | "untracked" | "renamed" | "conflict"
    pub is_staged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitStatusResult {
    pub is_git_repo: bool,
    pub repo_name: String,
    pub active_branch: String,
    #[serde(default)]
    pub ahead: usize,
    #[serde(default)]
    pub behind: usize,
    pub staged: Vec<GitFileItem>,
    pub unstaged: Vec<GitFileItem>,
    #[serde(default)]
    pub repo_root: Option<String>,
    #[serde(default)]
    pub error_kind: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
}

fn configure_git_cmd(cmd: &mut Command, ws_path: &Path) {
    cmd.current_dir(ws_path)
        // Prevent index.lock contention with external IDEs/CLIs (Git >= 2.14.2; ignored safely on older versions)
        .env("GIT_OPTIONAL_LOCKS", "0")
        // Force English diagnostic strings so error detection works on localized systems without altering UTF-8 paths
        .env("LC_MESSAGES", "C")
        .env("LANGUAGE", "en");

    crate::process_manager::hide_window(cmd);
}

fn windows_git_fallback_candidates() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let mut candidates = Vec::new();
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                let p = PathBuf::from(&base);
                if env_key == "LOCALAPPDATA" {
                    candidates.push(p.join("Programs").join("Git").join("cmd").join("git.exe"));
                    candidates.push(p.join("Programs").join("Git").join("bin").join("git.exe"));
                } else {
                    candidates.push(p.join("Git").join("cmd").join("git.exe"));
                    candidates.push(p.join("Git").join("bin").join("git.exe"));
                }
            }
        }
        candidates
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

pub fn run_git_command_with_envs(
    ws_path: &Path,
    args: &[&str],
    envs: &[(&str, &str)],
) -> Result<std::process::Output, String> {
    let mut cmd = Command::new("git");
    cmd.args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    configure_git_cmd(&mut cmd, ws_path);

    match cmd.output() {
        Ok(out) => Ok(out),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            for candidate in windows_git_fallback_candidates() {
                if candidate.is_file() {
                    let mut fallback = Command::new(&candidate);
                    fallback.args(args);
                    for (k, v) in envs {
                        fallback.env(k, v);
                    }
                    configure_git_cmd(&mut fallback, ws_path);
                    if let Ok(out) = fallback.output() {
                        return Ok(out);
                    }
                }
            }
            Err(format!("Git executable not found on PATH: {}", err))
        }
        Err(e) => Err(format!("Failed to execute git command {:?}: {}", args, e)),
    }
}

pub fn run_git_command(ws_path: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    run_git_command_with_envs(ws_path, args, &[])
}

/// Normalizes `git rev-parse --show-toplevel` paths (including MSYS2 `/c/repo` paths on Windows).
pub fn normalize_git_toplevel_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"');
    #[cfg(target_os = "windows")]
    {
        let bytes = trimmed.as_bytes();
        if bytes.len() >= 3
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && (bytes[2] == b'/' || bytes[2] == b'\\')
        {
            let drive = (bytes[1] as char).to_ascii_uppercase();
            let rest = trimmed[2..].replace('/', "\\");
            return PathBuf::from(format!("{}:{}", drive, rest));
        }
        PathBuf::from(trimmed.replace('/', "\\"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        PathBuf::from(trimmed)
    }
}

/// Resolves the Git repository root directory for `ws_path`, falling back to `ws_path` if unavailable.
/// Running Git commands against the top-level root guarantees monorepo subdirectories work identically.
pub fn resolve_git_workdir(ws_path: &Path) -> PathBuf {
    if let Ok(output) = run_git_command(ws_path, &["rev-parse", "--show-toplevel"]) {
        if output.status.success() {
            let top_str = String::from_utf8_lossy(&output.stdout);
            let candidate = normalize_git_toplevel_path(&top_str);
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    ws_path.to_path_buf()
}

enum GitRepoProbe {
    InsideRepo,
    NotARepo,
    DubiousOwnership(String),
    GitNotFound(String),
    Error(String),
}

fn parse_git_repo_error(output: &std::process::Output) -> GitRepoProbe {
    let err_str = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let err_lower = err_str.to_lowercase();
    if err_lower.contains("dubious ownership") || err_lower.contains("safe.directory") {
        return GitRepoProbe::DubiousOwnership(err_str);
    }
    if err_lower.contains("not a git repository") || err_str.is_empty() {
        return GitRepoProbe::NotARepo;
    }
    GitRepoProbe::Error(err_str)
}

fn probe_git_repo_state(ws_path: &Path) -> GitRepoProbe {
    match run_git_command(ws_path, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(output) => {
            if output.status.success() {
                let out_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if out_str == "true" {
                    return GitRepoProbe::InsideRepo;
                }
                return GitRepoProbe::NotARepo;
            }
            parse_git_repo_error(&output)
        }
        Err(err_msg) => {
            if err_msg.to_lowercase().contains("not found") {
                GitRepoProbe::GitNotFound(err_msg)
            } else {
                GitRepoProbe::Error(err_msg)
            }
        }
    }
}

/// Probes whether `ws_path` is inside a Git worktree and resolves `--show-toplevel` in a single spawn.
fn probe_and_resolve_repo(ws_path: &Path) -> (GitRepoProbe, Option<PathBuf>) {
    match run_git_command(ws_path, &["rev-parse", "--is-inside-work-tree", "--show-toplevel"]) {
        Ok(output) => {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let mut lines = stdout.lines();
                let is_inside = lines.next().map(|l| l.trim() == "true").unwrap_or(false);
                if !is_inside {
                    return (GitRepoProbe::NotARepo, None);
                }
                let root = lines
                    .next()
                    .map(normalize_git_toplevel_path)
                    .filter(|p| p.is_dir())
                    .unwrap_or_else(|| ws_path.to_path_buf());
                (GitRepoProbe::InsideRepo, Some(root))
            } else {
                (parse_git_repo_error(&output), None)
            }
        }
        Err(err_msg) => {
            let probe = if err_msg.to_lowercase().contains("not found") {
                GitRepoProbe::GitNotFound(err_msg)
            } else {
                GitRepoProbe::Error(err_msg)
            };
            (probe, None)
        }
    }
}

/// Parses a `git status --porcelain --branch` header line (`## ...`).
/// Returns `(Some(branch_name), ahead, behind)`, or `(None, 0, 0)` for detached HEAD so callers can resolve short SHA.
pub fn parse_porcelain_branch_line(line: &str) -> Option<(Option<String>, usize, usize)> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("## ")?.trim();

    if rest.starts_with("HEAD (no branch)") || rest.starts_with("HEAD (") {
        return Some((None, 0, 0));
    }
    if let Some(branch) = rest.strip_prefix("No commits yet on ") {
        let name = branch.trim();
        return Some(((!name.is_empty()).then(|| name.to_string()), 0, 0));
    }
    if let Some(branch) = rest.strip_prefix("Initial commit on ") {
        let name = branch.trim();
        return Some(((!name.is_empty()).then(|| name.to_string()), 0, 0));
    }

    if let Some((local, tracking_rest)) = rest.split_once("...") {
        let branch = local.trim();
        let mut ahead = 0usize;
        let mut behind = 0usize;
        if let Some(open_idx) = tracking_rest.rfind(" [") {
            let inside = tracking_rest[open_idx + 2..].trim_end_matches(']');
            for part in inside.split(',') {
                let p = part.trim();
                if let Some(n_str) = p.strip_prefix("ahead ") {
                    ahead = n_str.trim().parse::<usize>().unwrap_or(0);
                } else if let Some(n_str) = p.strip_prefix("behind ") {
                    behind = n_str.trim().parse::<usize>().unwrap_or(0);
                }
            }
        }
        return Some(((!branch.is_empty()).then(|| branch.to_string()), ahead, behind));
    }

    Some(((!rest.is_empty()).then(|| rest.to_string()), 0, 0))
}

/// Checks if directory is inside a git working tree
pub fn is_inside_git_repo(ws_path: &Path) -> bool {
    matches!(probe_git_repo_state(ws_path), GitRepoProbe::InsideRepo)
}

/// Checks whether HEAD resolves to an actual commit (false on freshly initialized unborn repos).
pub fn has_git_head(repo_root: &Path) -> bool {
    if let Ok(output) = run_git_command(repo_root, &["rev-parse", "--verify", "-q", "HEAD"]) {
        return output.status.success();
    }
    false
}

/// Retrieves the repository top-level folder name
#[allow(dead_code)]
pub fn get_git_repo_name(ws_path: &Path) -> String {
    let root = resolve_git_workdir(ws_path);
    if let Some(file_name) = root.file_name() {
        return file_name.to_string_lossy().to_string();
    }
    ws_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Workspace".to_string())
}

/// Retrieves the active branch name or short commit hash across all Git versions (1.8+ including unborn repos)
pub fn get_git_active_branch(ws_path: &Path) -> String {
    // 1. Universal across Git 1.8+ and works on unborn HEAD (fresh git init with 0 commits)
    if let Ok(output) = run_git_command(ws_path, &["symbolic-ref", "--short", "-q", "HEAD"]) {
        if output.status.success() {
            let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !branch.is_empty() {
                return branch;
            }
        }
    }
    // 2. Fallback for Git 2.22+
    if let Ok(output) = run_git_command(ws_path, &["branch", "--show-current"]) {
        if output.status.success() {
            let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !branch.is_empty() {
                return branch;
            }
        }
    }
    // 3. Fallback for detached HEAD
    if let Ok(output) = run_git_command(ws_path, &["rev-parse", "--short", "HEAD"]) {
        if output.status.success() {
            let hash = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !hash.is_empty() {
                return format!("detached ({})", hash);
            }
        }
    }
    "HEAD".to_string()
}

/// Checks if a file path is present in Git HEAD
pub fn is_file_in_git_head(ws_path: &Path, rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/");
    let target = format!("HEAD:{}", norm);
    let mut cmd = Command::new("git");
    cmd.args(["cat-file", "-e", &target])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    configure_git_cmd(&mut cmd, ws_path);
    if cmd.status().map(|s| s.success()).unwrap_or(false) {
        return true;
    }
    let repo_root = resolve_git_workdir(ws_path);
    if repo_root != ws_path {
        if let Ok(out) = run_git_command(&repo_root, &["cat-file", "-e", &target]) {
            return out.status.success();
        }
    }
    false
}

/// Checks if a file is currently tracked in Git (index or HEAD)
pub fn is_file_tracked_by_git(ws_path: &Path, rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/");
    let mut cmd = Command::new("git");
    cmd.args(["ls-files", "--error-unmatch", "--", &norm])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    configure_git_cmd(&mut cmd, ws_path);
    if cmd.status().map(|s| s.success()).unwrap_or(false) {
        return true;
    }
    let repo_root = resolve_git_workdir(ws_path);
    if repo_root != ws_path {
        if let Ok(out) = run_git_command(&repo_root, &["ls-files", "--error-unmatch", "--", &norm]) {
            return out.status.success();
        }
    }
    false
}

/// Unescapes C-quoted Git paths (e.g. `"src/my folder/caf\303\251.txt"` -> `src/my folder/café.txt`).
pub fn unescape_git_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if !(trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2) {
        return trimmed.to_string();
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let bytes = inner.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            match next {
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'"' => {
                    out.push(b'"');
                    i += 2;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'a' => {
                    out.push(0x07);
                    i += 2;
                }
                b'b' => {
                    out.push(0x08);
                    i += 2;
                }
                b'f' => {
                    out.push(0x0c);
                    i += 2;
                }
                b'v' => {
                    out.push(0x0b);
                    i += 2;
                }
                b'0'..=b'3' if i + 3 < bytes.len()
                    && (b'0'..=b'7').contains(&bytes[i + 2])
                    && (b'0'..=b'7').contains(&bytes[i + 3]) =>
                {
                    let val = ((next - b'0') << 6)
                        | ((bytes[i + 2] - b'0') << 3)
                        | (bytes[i + 3] - b'0');
                    out.push(val);
                    i += 4;
                }
                _ => {
                    out.push(next);
                    i += 2;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Parses porcelain v1 status into staged and unstaged GitFileItems
pub fn parse_porcelain_v1(output: &str) -> (Vec<GitFileItem>, Vec<GitFileItem>) {
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();

    for line in output.lines() {
        if line.len() < 3 {
            continue;
        }

        let bytes = line.as_bytes();
        let index_char = bytes[0] as char;
        let worktree_char = bytes[1] as char;
        let raw_path = line[3..].trim_end();

        // Handle rename/copy syntax: "orig -> dest" (ignoring " -> " inside quotes if possible)
        let path = if let Some(idx) = raw_path.rfind(" -> ") {
            unescape_git_path(&raw_path[idx + 4..])
        } else {
            unescape_git_path(raw_path)
        };

        if path.is_empty() {
            continue;
        }

        // Unmerged / conflict states (UU, AA, DD, AU, UA, DU, UD)
        if index_char == 'U'
            || worktree_char == 'U'
            || (index_char == 'A' && worktree_char == 'A')
            || (index_char == 'D' && worktree_char == 'D')
        {
            unstaged.push(GitFileItem {
                path: path.clone(),
                status: "conflict".to_string(),
                is_staged: false,
            });
            continue;
        }

        // Staged changes (Index)
        match index_char {
            'M' | 'T' => staged.push(GitFileItem {
                path: path.clone(),
                status: "modified".to_string(),
                is_staged: true,
            }),
            'A' => staged.push(GitFileItem {
                path: path.clone(),
                status: "added".to_string(),
                is_staged: true,
            }),
            'D' => staged.push(GitFileItem {
                path: path.clone(),
                status: "deleted".to_string(),
                is_staged: true,
            }),
            'R' => staged.push(GitFileItem {
                path: path.clone(),
                status: "renamed".to_string(),
                is_staged: true,
            }),
            'C' => staged.push(GitFileItem {
                path: path.clone(),
                status: "added".to_string(),
                is_staged: true,
            }),
            _ => {}
        }

        // Unstaged changes (Worktree)
        match worktree_char {
            'M' | 'T' => unstaged.push(GitFileItem {
                path: path.clone(),
                status: "modified".to_string(),
                is_staged: false,
            }),
            'A' => unstaged.push(GitFileItem {
                path: path.clone(),
                status: "added".to_string(),
                is_staged: false,
            }),
            'D' => unstaged.push(GitFileItem {
                path: path.clone(),
                status: "deleted".to_string(),
                is_staged: false,
            }),
            '?' => unstaged.push(GitFileItem {
                path: path.clone(),
                status: "untracked".to_string(),
                is_staged: false,
            }),
            _ => {}
        }
    }

    (staged, unstaged)
}

#[tauri::command]
pub async fn git_get_status(workspace_dir: String) -> Result<GitStatusResult, String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.exists() {
            return Err("Workspace directory does not exist".to_string());
        }

        let fallback_name = ws_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Workspace".to_string());

        let (probe, probed_root) = probe_and_resolve_repo(&ws_path);
        match probe {
            GitRepoProbe::InsideRepo => {}
            GitRepoProbe::NotARepo => {
                return Ok(GitStatusResult {
                    is_git_repo: false,
                    repo_name: fallback_name,
                    active_branch: String::new(),
                    ahead: 0,
                    behind: 0,
                    staged: Vec::new(),
                    unstaged: Vec::new(),
                    repo_root: None,
                    error_kind: None,
                    error_message: None,
                });
            }
            GitRepoProbe::DubiousOwnership(msg) => {
                return Ok(GitStatusResult {
                    is_git_repo: false,
                    repo_name: fallback_name,
                    active_branch: String::new(),
                    ahead: 0,
                    behind: 0,
                    staged: Vec::new(),
                    unstaged: Vec::new(),
                    repo_root: None,
                    error_kind: Some("dubious_ownership".to_string()),
                    error_message: Some(msg),
                });
            }
            GitRepoProbe::GitNotFound(msg) => {
                return Ok(GitStatusResult {
                    is_git_repo: false,
                    repo_name: fallback_name,
                    active_branch: String::new(),
                    ahead: 0,
                    behind: 0,
                    staged: Vec::new(),
                    unstaged: Vec::new(),
                    repo_root: None,
                    error_kind: Some("git_not_found".to_string()),
                    error_message: Some(msg),
                });
            }
            GitRepoProbe::Error(msg) => {
                return Ok(GitStatusResult {
                    is_git_repo: false,
                    repo_name: fallback_name,
                    active_branch: String::new(),
                    ahead: 0,
                    behind: 0,
                    staged: Vec::new(),
                    unstaged: Vec::new(),
                    repo_root: None,
                    error_kind: Some("git_error".to_string()),
                    error_message: Some(msg),
                });
            }
        }

        let repo_root = probed_root.unwrap_or_else(|| ws_path.clone());
        let repo_name = repo_root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(fallback_name);

        // Fetch branch header + ahead/behind + full file statuses in one `git status --porcelain --branch -uall` call.
        // Fall back gracefully on ultra-old Git versions without `-c core.quotepath=false` or `=v1`.
        let output = match run_git_command(
            &repo_root,
            &["-c", "core.quotepath=false", "status", "--porcelain=v1", "--branch", "-uall"],
        ) {
            Ok(out) if out.status.success() => out,
            _ => match run_git_command(
                &repo_root,
                &["-c", "core.quotepath=false", "status", "--porcelain", "--branch", "-uall"],
            ) {
                Ok(out) if out.status.success() => out,
                _ => run_git_command(&repo_root, &["status", "--porcelain", "--branch", "-uall"])?,
            },
        };
        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr);
            return Err(format!("git status failed: {}", err_msg));
        }

        let stdout_str = String::from_utf8_lossy(&output.stdout);
        let first_line = stdout_str.lines().next().unwrap_or("");
        let (parsed_branch, ahead, behind) = parse_porcelain_branch_line(first_line)
            .unwrap_or((None, 0, 0));
        let active_branch = match parsed_branch {
            Some(branch) => branch,
            None => get_git_active_branch(&repo_root),
        };
        let (staged, unstaged) = parse_porcelain_v1(&stdout_str);

        Ok(GitStatusResult {
            is_git_repo: true,
            repo_name,
            active_branch,
            ahead,
            behind,
            staged,
            unstaged,
            repo_root: Some(repo_root.to_string_lossy().to_string()),
            error_kind: None,
            error_message: None,
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_trust_repository(workspace_dir: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.exists() {
            return Err("Workspace directory does not exist".to_string());
        }
        let norm_dir = ws_path
            .canonicalize()
            .unwrap_or_else(|_| ws_path.clone())
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .replace('\\', "/");
        let output = run_git_command(
            &ws_path,
            &["config", "--global", "--add", "safe.directory", &norm_dir],
        )?;
        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Failed to trust repository: {}", err_msg.trim()));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_init_repo(workspace_dir: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.exists() || !ws_path.is_dir() {
            return Err("Workspace directory does not exist".to_string());
        }
        let output = run_git_command(&ws_path, &["init"])?;
        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Failed to initialize Git repository: {}", err_msg.trim()));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_stage_file(workspace_dir: String, path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);
        let normalized = path.replace('\\', "/");
        let output = run_git_command(&repo_root, &["add", "--", &normalized])?;
        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Failed to stage file {}: {}", path, err_msg));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_unstage_file(workspace_dir: String, path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);
        let normalized = path.replace('\\', "/");

        if !has_git_head(&repo_root) {
            // Unborn repository (0 commits): remove from index without deleting working tree file
            let rm_out = run_git_command(&repo_root, &["rm", "--cached", "-r", "-f", "-q", "--", &normalized])?;
            if !rm_out.status.success() {
                let err_msg = String::from_utf8_lossy(&rm_out.stderr);
                return Err(format!("Failed to unstage file {}: {}", path, err_msg));
            }
            return Ok(());
        }

        // Try `git restore --staged` (Git >= 2.23), fall back cleanly to `git reset -q HEAD` (Git < 2.23)
        if let Ok(out) = run_git_command(&repo_root, &["restore", "--staged", "--", &normalized]) {
            if out.status.success() {
                return Ok(());
            }
        }
        let reset_out = run_git_command(&repo_root, &["reset", "-q", "HEAD", "--", &normalized])?;
        if !reset_out.status.success() {
            let err_msg = String::from_utf8_lossy(&reset_out.stderr);
            return Err(format!("Failed to unstage file {}: {}", path, err_msg));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_stage_all(workspace_dir: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);
        let output = run_git_command(&repo_root, &["add", "-A"])?;
        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Failed to stage all files: {}", err_msg));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_unstage_all(workspace_dir: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);

        if !has_git_head(&repo_root) {
            let rm_out = run_git_command(&repo_root, &["rm", "--cached", "-r", "-f", "-q", "."])?;
            if !rm_out.status.success() {
                let err_msg = String::from_utf8_lossy(&rm_out.stderr);
                return Err(format!("Failed to unstage all files: {}", err_msg));
            }
            return Ok(());
        }

        if let Ok(out) = run_git_command(&repo_root, &["restore", "--staged", "."]) {
            if out.status.success() {
                return Ok(());
            }
        }
        let reset_out = run_git_command(&repo_root, &["reset", "-q", "HEAD"])?;
        if !reset_out.status.success() {
            let err_msg = String::from_utf8_lossy(&reset_out.stderr);
            return Err(format!("Failed to unstage all files: {}", err_msg));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

fn validate_repo_relative_path(raw: &str) -> Result<String, String> {
    let normalized = raw.trim().replace('\\', "/");
    let p = Path::new(&normalized);
    if normalized.is_empty()
        || p.is_absolute()
        || !p
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(format!("Invalid repository-relative path: {}", raw));
    }
    Ok(normalized)
}

#[tauri::command]
pub async fn git_undo_change(
    workspace_dir: String,
    path: String,
    is_untracked: bool,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);
        let normalized = validate_repo_relative_path(&path)?;

        let in_head = is_file_in_git_head(&repo_root, &normalized);

        if in_head && !is_untracked {
            // Tracked file committed in HEAD: restore from HEAD across ALL Git versions
            let _ = run_git_command(&repo_root, &["reset", "-q", "HEAD", "--", &normalized]);
            let _ = run_git_command(&repo_root, &["restore", "--staged", "--", &normalized]);

            let checkout_res = run_git_command(&repo_root, &["checkout", "HEAD", "--", &normalized]);
            if !checkout_res.as_ref().map(|o| o.status.success()).unwrap_or(false) {
                let restore_res = run_git_command(
                    &repo_root,
                    &["restore", "--source=HEAD", "--staged", "--worktree", "--", &normalized],
                );
                if !restore_res.as_ref().map(|o| o.status.success()).unwrap_or(false) {
                    let plain_restore = run_git_command(&repo_root, &["restore", "--", &normalized])?;
                    if !plain_restore.status.success() {
                        let err_msg = String::from_utf8_lossy(&plain_restore.stderr);
                        return Err(format!("Failed to discard changes in {}: {}", path, err_msg.trim()));
                    }
                }
            }
        } else {
            // File was newly added (A), untracked (??), or created during editing (not present in HEAD)
            let _ = run_git_command(&repo_root, &["rm", "-f", "--cached", "--", &normalized]);
            if has_git_head(&repo_root) {
                let _ = run_git_command(&repo_root, &["reset", "-q", "HEAD", "--", &normalized]);
            }

            let disk_path = repo_root.join(&normalized);
            if disk_path.is_file() {
                std::fs::remove_file(&disk_path)
                    .map_err(|e| format!("Failed to delete file {}: {}", path, e))?;
            } else if disk_path.is_dir() {
                std::fs::remove_dir_all(&disk_path)
                    .map_err(|e| format!("Failed to delete directory {}: {}", path, e))?;
            }
            let _ = run_git_command(&repo_root, &["clean", "-fd", "--", &normalized]);
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_undo_all(workspace_dir: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);
        // 1. Universal hard reset to HEAD: discards all staged and unstaged tracked modifications/deletions
        let reset_res = if has_git_head(&repo_root) {
            run_git_command(&repo_root, &["reset", "--hard", "HEAD"])
        } else {
            // Unborn repo with 0 commits: clear index without failing
            let _ = run_git_command(&repo_root, &["rm", "-rf", "--cached", "."]);
            run_git_command(&repo_root, &["checkout", "-f"])
        };
        if !reset_res.as_ref().map(|o| o.status.success()).unwrap_or(false) {
            let _ = run_git_command(&repo_root, &["rm", "-rf", "--cached", "."]);
            let _ = run_git_command(&repo_root, &["checkout", "-f"]);
        }
        // 2. Clean all untracked files and directories
        let clean_res = run_git_command(&repo_root, &["clean", "-fd"])?;
        if !clean_res.status.success() {
            let err_msg = String::from_utf8_lossy(&clean_res.stderr);
            return Err(format!("Failed to clean untracked files: {}", err_msg));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_commit(
    workspace_dir: String,
    message: String,
    commit_all: bool,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);
        let trimmed_msg = message.trim();
        if trimmed_msg.is_empty() {
            return Err("Commit message cannot be empty".to_string());
        }

        let output = if commit_all {
            let stage_res = run_git_command(&repo_root, &["add", "-A"])?;
            if !stage_res.status.success() {
                let err = String::from_utf8_lossy(&stage_res.stderr);
                return Err(format!("Failed to stage changes before committing: {}", err));
            }
            run_git_command(&repo_root, &["commit", "-m", trimmed_msg])?
        } else {
            run_git_command(&repo_root, &["commit", "-m", trimmed_msg])?
        };

        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr);
            let out_msg = String::from_utf8_lossy(&output.stdout);
            return Err(format!("Git commit failed: {} {}", err_msg, out_msg).trim().to_string());
        }

        let commit_summary = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(commit_summary)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

pub fn run_git_remote_command(ws_path: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    run_git_command_with_envs(ws_path, args, &[("GIT_TERMINAL_PROMPT", "0")])
}

fn resolve_default_remote(repo_root: &Path) -> String {
    if let Ok(out) = run_git_command(repo_root, &["remote"]) {
        if out.status.success() {
            let remotes: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if remotes.iter().any(|r| r == "origin") {
                return "origin".to_string();
            }
            if let Some(first) = remotes.into_iter().next() {
                return first;
            }
        }
    }
    "origin".to_string()
}

#[tauri::command]
pub async fn git_pull(workspace_dir: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.exists() {
            return Err("Workspace directory does not exist".to_string());
        }
        if !is_inside_git_repo(&ws_path) {
            return Err("Workspace is not inside a Git repository".to_string());
        }
        let repo_root = resolve_git_workdir(&ws_path);

        let output = run_git_remote_command(&repo_root, &["pull"])?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            let out = String::from_utf8_lossy(&output.stdout);
            let full_err = format!("{}\n{}", err.trim(), out.trim()).trim().to_string();

            if full_err.contains("CONFLICT") || full_err.contains("merge failed") {
                return Err(format!("Pull resulted in merge conflicts. Please resolve conflicts: {}", full_err));
            }
            if full_err.contains("Authentication failed")
                || full_err.contains("could not read Username")
                || full_err.contains("Permission denied")
            {
                return Err("Authentication failed. Please verify your Git credentials or SSH keys.".to_string());
            }
            return Err(format!("Git pull failed: {}", full_err));
        }

        let summary = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(if summary.is_empty() {
            "Already up to date.".to_string()
        } else {
            summary
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_push(workspace_dir: String, set_upstream: bool) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.exists() {
            return Err("Workspace directory does not exist".to_string());
        }
        if !is_inside_git_repo(&ws_path) {
            return Err("Workspace is not inside a Git repository".to_string());
        }
        let repo_root = resolve_git_workdir(&ws_path);

        let branch = get_git_active_branch(&repo_root);
        let is_detached = branch == "HEAD" || branch.starts_with("detached (");
        let has_upstream = run_git_command(
            &repo_root,
            &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"],
        )
        .map(|o| o.status.success())
        .unwrap_or(false);

        let output = if set_upstream || !has_upstream {
            if is_detached {
                return Err("Cannot push from a detached HEAD. Please check out a branch first.".to_string());
            }
            let remote = resolve_default_remote(&repo_root);
            run_git_remote_command(&repo_root, &["push", "-u", &remote, &branch])?
        } else {
            let res = run_git_remote_command(&repo_root, &["push"])?;
            if !res.status.success() {
                let err_str = String::from_utf8_lossy(&res.stderr);
                if (err_str.contains("no upstream branch") || err_str.contains("set-upstream")) && !is_detached {
                    let remote = resolve_default_remote(&repo_root);
                    run_git_remote_command(&repo_root, &["push", "-u", &remote, &branch])?
                } else {
                    res
                }
            } else {
                res
            }
        };

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            let out = String::from_utf8_lossy(&output.stdout);
            let full_err = format!("{}\n{}", err.trim(), out.trim()).trim().to_string();

            if full_err.contains("Authentication failed")
                || full_err.contains("could not read Username")
                || full_err.contains("Permission denied")
            {
                return Err("Authentication failed. Please verify your Git credentials or SSH keys.".to_string());
            }
            if full_err.contains("non-fast-forward") || full_err.contains("[rejected]") {
                return Err("Push rejected: Remote repository has newer changes. Please pull first.".to_string());
            }
            return Err(format!("Git push failed: {}", full_err));
        }

        let err_msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let out_msg = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let summary = format!("{}\n{}", out_msg, err_msg).trim().to_string();
        Ok(if summary.is_empty() {
            "Pushed successfully.".to_string()
        } else {
            summary
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Runs `git diff` safely across all Git versions (with fallback when `--ignore-cr-at-eol` is unsupported on Git < 2.16)
/// and ignores user-configured `diff.external` / `diff.noprefix` / `diff.mnemonicPrefix`.
fn run_git_diff_compat(
    repo_root: &Path,
    extra_args: &[&str],
    tail_args: &[&str],
) -> Result<std::process::Output, String> {
    // 1. Modern Git (>= 2.16): ignore whitespace & CRLF, disable external diff & mnemonic prefixes
    let mut args1 = vec![
        "-c", "diff.noprefix=false",
        "-c", "diff.mnemonicPrefix=false",
        "diff", "--no-ext-diff", "-M",
    ];
    args1.extend_from_slice(extra_args);
    args1.extend_from_slice(&["-w", "--ignore-cr-at-eol", "-U3"]);
    args1.extend_from_slice(tail_args);
    if let Ok(out) = run_git_command(repo_root, &args1) {
        if out.status.success() {
            return Ok(out);
        }
    }

    // 2. Legacy Git (< 2.16): `--ignore-cr-at-eol` did not exist; retry with `-w -U3`
    let mut args2 = vec![
        "-c", "diff.noprefix=false",
        "-c", "diff.mnemonicPrefix=false",
        "diff", "--no-ext-diff", "-M",
    ];
    args2.extend_from_slice(extra_args);
    args2.extend_from_slice(&["-w", "-U3"]);
    args2.extend_from_slice(tail_args);
    if let Ok(out) = run_git_command(repo_root, &args2) {
        if out.status.success() {
            return Ok(out);
        }
    }

    // 3. Minimal fallback without `-c`
    let mut args3 = vec!["diff", "--no-ext-diff"];
    args3.extend_from_slice(extra_args);
    args3.extend_from_slice(&["-U3"]);
    args3.extend_from_slice(tail_args);
    run_git_command(repo_root, &args3)
}

#[tauri::command]
pub async fn git_get_file_diff(
    workspace_dir: String,
    path: String,
    is_staged: bool,
) -> Result<FileChangeSummary, String> {
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        let repo_root = resolve_git_workdir(&ws_path);
        let normalized = path.replace('\\', "/");

        let is_tracked = is_file_tracked_by_git(&repo_root, &normalized)
            || is_file_in_git_head(&repo_root, &normalized);

        if !is_tracked {
            // Untracked newly created file: read from disk and format additions
            let disk_file = repo_root.join(&normalized);
            let raw_bytes = if disk_file.is_file() {
                std::fs::read(&disk_file).unwrap_or_default()
            } else {
                Vec::new()
            };

            if is_binary_content(&raw_bytes) {
                let size_kb = (raw_bytes.len() as f64) / 1024.0;
                return Ok(FileChangeSummary {
                    file_path: normalized,
                    status: "created".to_string(),
                    additions: 0,
                    deletions: 0,
                    diff_text: format!("Binary file created ({:.1} KB) — line diff not available.", size_kb),
                    original_content: String::new(),
                    current_content: String::new(),
                });
            }

            let raw_content = String::from_utf8_lossy(&raw_bytes).to_string();
            let clean_content = raw_content.replace("\r\n", "\n").replace('\r', "\n");
            let lines: Vec<&str> = clean_content.lines().collect();
            let additions = lines.len();
            let mut diff_text = format!("--- /dev/null\n+++ b/{}\n@@ -0,0 +1,{} @@\n", normalized, lines.len());
            for line in &lines {
                diff_text.push('+');
                diff_text.push_str(line);
                diff_text.push('\n');
            }
            if lines.is_empty() {
                diff_text = format!("--- /dev/null\n+++ b/{}\n@@ -0,0 +0,0 @@\n [Empty file created]\n", normalized);
            }

            return Ok(FileChangeSummary {
                file_path: normalized,
                status: "created".to_string(),
                additions,
                deletions: 0,
                diff_text,
                original_content: String::new(),
                current_content: clean_content,
            });
        }

        // Tracked file: Execute version-safe system git diff
        let extra: &[&str] = if is_staged { &["--cached"] } else { &[] };
        let diff_res = run_git_diff_compat(&repo_root, extra, &["--", &normalized]);
        let mut diff_text = String::new();
        let mut additions = 0;
        let mut deletions = 0;
        let mut is_deleted = false;
        let mut is_new = false;
        let mut got_git_diff = false;

        if let Ok(out) = diff_res {
            if out.status.success() {
                got_git_diff = true;
                let stdout_str = String::from_utf8_lossy(&out.stdout);
                let trimmed = stdout_str.trim();

                if trimmed.is_empty() {
                    diff_text = "No substantive code changes detected.\nOnly whitespace, indentation, or line-ending (CRLF/LF) differences exist between this file and the Git baseline.".to_string();
                } else {
                    let (adds, dels, new_flag, deleted_flag) = count_unified_diff_changes(&stdout_str);
                    additions = adds;
                    deletions = dels;
                    is_new = new_flag;
                    is_deleted = deleted_flag;
                    diff_text = stdout_str.to_string();
                }
            }
        }

        // Read clean baseline and current content (CRLF normalized to \n)
        let original_content = if is_staged {
            run_git_command(&repo_root, &["show", &format!("HEAD:{}", normalized)])
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n").replace('\r', "\n"))
                .unwrap_or_default()
        } else {
            run_git_command(&repo_root, &["show", &format!(":{}", normalized)])
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n").replace('\r', "\n"))
                .unwrap_or_else(|| {
                    run_git_command(&repo_root, &["show", &format!("HEAD:{}", normalized)])
                        .ok()
                        .filter(|o| o.status.success())
                        .map(|o| String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n").replace('\r', "\n"))
                        .unwrap_or_default()
                })
        };

        let current_content = if is_staged {
            run_git_command(&repo_root, &["show", &format!(":{}", normalized)])
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n").replace('\r', "\n"))
                .unwrap_or_default()
        } else {
            let disk_file = repo_root.join(&normalized);
            if disk_file.is_file() {
                std::fs::read_to_string(&disk_file)
                    .unwrap_or_default()
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
            } else {
                String::new()
            }
        };

        // Fallback in-memory diff if git diff command failed
        if !got_git_diff {
            let orig_norm = original_content.replace("\r\n", "\n").replace('\r', "\n");
            let curr_norm = current_content.replace("\r\n", "\n").replace('\r', "\n");
            let orig_lines: Vec<&str> = orig_norm.lines().map(|l| l.trim_end()).collect();
            let curr_lines: Vec<&str> = curr_norm.lines().map(|l| l.trim_end()).collect();

            if orig_lines == curr_lines {
                diff_text = "No substantive code changes detected.\nOnly whitespace, indentation, or line-ending (CRLF/LF) differences exist between this file and the Git baseline.".to_string();
            } else {
                let diff = TextDiff::from_lines(&orig_norm, &curr_norm);
                let mut fallback_text = String::new();
                for (idx, group) in diff.grouped_ops(3).iter().enumerate() {
                    if idx > 0 {
                        fallback_text.push_str("@@ ... @@\n");
                    }
                    for op in group {
                        for change in diff.iter_changes(op) {
                            let sign = match change.tag() {
                                ChangeTag::Delete => {
                                    deletions += 1;
                                    "-"
                                }
                                ChangeTag::Insert => {
                                    additions += 1;
                                    "+"
                                }
                                ChangeTag::Equal => " ",
                            };
                            fallback_text.push_str(sign);
                            fallback_text.push_str(change.value());
                        }
                    }
                }
                diff_text = fallback_text;
            }
        }

        let status = if is_new || (original_content.is_empty() && !current_content.is_empty()) {
            "created".to_string()
        } else if is_deleted || (!original_content.is_empty() && current_content.is_empty()) {
            "deleted".to_string()
        } else {
            "modified".to_string()
        };

        Ok(FileChangeSummary {
            file_path: normalized,
            status,
            additions,
            deletions,
            diff_text,
            original_content,
            current_content,
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Extracts story/ticket references, developer intent, and commit type from active chat or prompt hints
pub fn extract_commit_context(hint: &str) -> (Option<String>, Option<String>, Option<&'static str>) {
    let trimmed = hint.trim();
    if trimmed.is_empty() {
        return (None, None, None);
    }

    // 1. Look for ticket / story key in words:
    let mut ticket: Option<String> = None;
    let words: Vec<&str> = trimmed.split_whitespace().collect();

    for (i, word) in words.iter().enumerate() {
        let clean = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '#' && c != '-');

        // Matches e.g. #123, #45
        if clean.starts_with('#') && clean.len() > 1 && clean[1..].chars().all(|c| c.is_ascii_digit()) {
            ticket = Some(clean.to_string());
            break;
        }

        // Matches e.g. PROJ-104, JIRA-42, AUTH-1
        if let Some(dash_idx) = clean.find('-') {
            let prefix = &clean[..dash_idx];
            let suffix = &clean[dash_idx + 1..];
            if !prefix.is_empty()
                && prefix.len() <= 10
                && prefix.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && !suffix.is_empty()
                && suffix.chars().all(|c| c.is_ascii_digit())
            {
                ticket = Some(clean.to_string());
                break;
            }
        }

        // Matches e.g. "story 104", "issue #45", "ticket 22"
        let lower = word.to_lowercase();
        let stripped_word = lower.trim_matches(|c: char| !c.is_alphanumeric());
        if (stripped_word == "story" || stripped_word == "issue" || stripped_word == "task" || stripped_word == "ticket")
            && i + 1 < words.len()
        {
            let next_word = words[i + 1].trim_matches(|c: char| !c.is_alphanumeric() && c != '#');
            if !next_word.is_empty() {
                ticket = Some(if next_word.starts_with('#') {
                    next_word.to_string()
                } else if next_word.chars().all(|c| c.is_ascii_digit()) {
                    format!("#{}", next_word)
                } else {
                    next_word.to_string()
                });
                break;
            }
        }
    }

    // 2. Extract user intent from first meaningful sentence or line
    let first_line = trimmed.lines().next().unwrap_or(trimmed);

    // Strip @ mentions like @src/... or @git:diff
    let mention_filtered: Vec<&str> = first_line
        .split_whitespace()
        .filter(|w| !w.starts_with('@'))
        .collect();
    let mut clean_line = mention_filtered.join(" ");

    // Remove leading phrases like "Please ", "Can you ", "We need to ", "I want to "
    let lower_line = clean_line.to_lowercase();
    let prefixes = [
        "please ",
        "can you ",
        "could you ",
        "we need to ",
        "i want to ",
        "let's ",
        "task: ",
        "story: ",
        "issue: ",
    ];
    for p in prefixes {
        if lower_line.starts_with(p) {
            clean_line = clean_line[p.len()..].trim().to_string();
            break;
        }
    }

    // If clean_line contains punctuation (. / ! / ?), take up to first sentence
    if let Some(period_idx) = clean_line.find(['.', '!', '?']) {
        clean_line = clean_line[..period_idx].trim().to_string();
    }

    // Truncate to reasonable length for commit header (max 55 chars)
    if clean_line.len() > 55 {
        if let Some(space_idx) = clean_line[..55].rfind(' ') {
            clean_line = clean_line[..space_idx].trim().to_string();
        } else {
            clean_line.truncate(55);
        }
    }

    // Lowercase first letter of intent
    let intent = if !clean_line.is_empty() {
        let mut chars = clean_line.chars();
        let first = chars.next().unwrap();
        let rest: String = chars.collect();
        Some(format!("{}{}", first.to_lowercase(), rest))
    } else {
        None
    };

    // 3. Detect commit type from context
    let lower_all = trimmed.to_lowercase();
    let commit_type = if lower_all.contains("fix") || lower_all.contains("bug") || lower_all.contains("error") || lower_all.contains("crash") || lower_all.contains("issue") {
        Some("fix")
    } else if lower_all.contains("add") || lower_all.contains("create") || lower_all.contains("implement") || lower_all.contains("feature") || lower_all.contains("support") {
        Some("feat")
    } else if lower_all.contains("refactor") || lower_all.contains("clean") || lower_all.contains("simplify") || lower_all.contains("restructure") {
        Some("refactor")
    } else if lower_all.contains("test") || lower_all.contains("spec") || lower_all.contains("coverage") {
        Some("test")
    } else if lower_all.contains("doc") || lower_all.contains("readme") {
        Some("docs")
    } else if lower_all.contains("perf") || lower_all.contains("optimize") {
        Some("perf")
    } else {
        None
    };

    (ticket, intent, commit_type)
}

pub fn clean_commit_output(raw: &str) -> String {
    let cleaned = crate::commands::strip_ansi_and_control_chars(raw);
    let mut text = cleaned.trim();
    if text.starts_with("```") {
        if let Some(first_newline) = text.find('\n') {
            text = text[first_newline + 1..].trim();
        }
    }
    if text.ends_with("```") {
        if let Some(last_backticks) = text.rfind("```") {
            text = text[..last_backticks].trim();
        }
    }
    text.to_string()
}

/// Validates whether the LLM output is a genuine conventional commit message or a refusal/error explanation
pub fn is_valid_commit_message(msg: &str) -> bool {
    let trimmed = msg.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lower = trimmed.to_lowercase();

    // Rejection signatures: model refusals, missing diff errors, environment notices
    let refusal_signatures = [
        "no git diff",
        "no diff was included",
        "no diff provided",
        "shell execution is not enabled",
        "direct shell execution",
        "cannot retrieve git diff",
        "unable to retrieve",
        "please provide the git diff",
        "please provide a git diff",
        "please provide a diff",
        "i cannot generate",
        "i am unable to generate",
        "it appears that no",
        "as an ai",
        "i do not have access",
        "error when talking to gemini",
        "modelnotfounderror",
    ];

    for sig in refusal_signatures {
        if lower.contains(sig) {
            return false;
        }
    }

    // Must have a reasonable first line (header) under 100 characters
    let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
    if first_line.is_empty() || first_line.len() > 100 {
        return false;
    }

    // Standard conventional commit prefixes
    let conventional_types = [
        "feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert",
    ];

    let has_conventional_prefix = conventional_types.iter().any(|t| {
        first_line.starts_with(&format!("{}:", t))
            || first_line.starts_with(&format!("{}!:", t))
            || first_line.starts_with(&format!("{}(", t))
    });

    let imperative_prefixes = [
        "add ", "update ", "fix ", "remove ", "implement ", "refactor ", "support ", "create ", "enhance ",
    ];
    let has_imperative_prefix = imperative_prefixes.iter().any(|p| first_line.to_lowercase().starts_with(p));

    has_conventional_prefix || has_imperative_prefix
}

#[allow(dead_code)]
pub fn generate_commit_message_with_llm(
    ws_path: &Path,
    full_diff: &str,
    context_hint: Option<&str>,
) -> Result<String, String> {
    generate_commit_message_with_llm_for_engine("gemini", ws_path, full_diff, context_hint)
}

pub fn build_agy_commit_print_args(prompt: &str) -> Vec<String> {
    let mut arg_prompt = prompt.to_string();
    if arg_prompt.len() > 6000 {
        let mut end = 6000;
        while end > 0 && !arg_prompt.is_char_boundary(end) {
            end -= 1;
        }
        arg_prompt.truncate(end);
        arg_prompt.push_str("\n... [diff truncated]");
    }
    vec![
        "-p".to_string(),
        arg_prompt,
        "--disable-slash-commands".to_string(),
        "--print-timeout".to_string(),
        "10s".to_string(),
        "--output-format".to_string(),
        "text".to_string(),
    ]
}

pub fn generate_commit_message_with_llm_for_engine(
    engine: &str,
    ws_path: &Path,
    full_diff: &str,
    context_hint: Option<&str>,
) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::process::Stdio;

    let trimmed_diff = full_diff.trim();
    if trimmed_diff.is_empty() {
        return Err("No git diff available to generate LLM commit message".to_string());
    }

    let adapter = crate::engines::get_adapter(engine);
    let engine_desc = adapter.static_descriptor();
    let is_gemini = adapter.id() == "gemini";

    let bin = adapter
        .find_executable()
        .ok_or_else(|| format!("{} executable not found", engine_desc.short_name))?;

    let bin_path_str = bin.to_string_lossy().to_string();
    let is_batch = bin_path_str.to_lowercase().ends_with(".cmd") || bin_path_str.to_lowercase().ends_with(".bat");

    let context_section = if let Some(hint) = context_hint {
        if !hint.trim().is_empty() {
            format!("\nContext & Task Intent:\n{}\n", hint.trim())
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let prompt = format!(
        "You are an expert Git commit generator. Analyze the following Git diff and context to generate a concise Conventional Commit message following the Conventional Commits specification (e.g. feat, fix, refactor, docs, test, chore).\n\
Rules:\n\
- Output ONLY the raw commit message (one-line subject, blank line, and brief bullet points).\n\
- Do NOT wrap your output in markdown code fences or backticks.\n\
- If an issue or story key (e.g. #123, PROJ-104) is present in the context, reference it in the commit subject or body.\n\
- Keep the subject line under 72 characters.\n\
{}\n\
Git Diff:\n{}",
        context_section,
        trimmed_diff
    );

    let mut uses_stdin_prompt = false;
    let mut cmd = if is_gemini {
        uses_stdin_prompt = true;
        // On Windows, if bin is a .cmd wrapper from npm, prefer invoking node + gemini.js directly to avoid cmd.exe
        #[cfg(target_os = "windows")]
        let direct_js = if is_batch {
            bin.parent().and_then(|p| {
                let js = p.join("node_modules").join("@google").join("gemini-cli").join("bundle").join("gemini.js");
                if js.is_file() { Some(js) } else { None }
            })
        } else {
            None
        };
        #[cfg(not(target_os = "windows"))]
        let direct_js: Option<PathBuf> = None;

        if let Some(js_path) = direct_js {
            let mut c = Command::new("node");
            c.arg(&js_path);
            c.args([
                "--skip-trust",
                "-p",
                "Generate a concise Conventional Commit message based on the input git diff.",
                "--model",
                "gemini-3.8-flash",
                "--output-format",
                "text",
            ]);
            crate::process_manager::hide_window(&mut c);
            c
        } else {
            let args = adapter.build_headless_prompt_args(
                Some("gemini-3.8-flash"),
                "Generate a concise Conventional Commit message based on the input git diff.",
                "text",
            );
            crate::process_manager::ProcessSupervisor::build_cli_command(&bin, &args)
        }
    } else if adapter.id() == "agy" {
        let args = build_agy_commit_print_args(&prompt);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        crate::process_manager::ProcessSupervisor::build_cli_command(&bin, &arg_refs)
    } else {
        // Keep CLI argument size safely below Windows CreateProcess limits
        let mut arg_prompt = prompt.clone();
        if arg_prompt.len() > 6000 {
            arg_prompt.truncate(6000);
            arg_prompt.push_str("\n... [diff truncated]");
        }
        let args = adapter.build_headless_prompt_args(None, &arg_prompt, "text");
        crate::process_manager::ProcessSupervisor::build_cli_command(&bin, &args)
    };

    cmd.current_dir(ws_path);
    cmd.stdin(if uses_stdin_prompt { Stdio::piped() } else { Stdio::null() });
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.env("CI", "true");
    cmd.env("PAGER", "cat");
    cmd.env("GIT_PAGER", "cat");
    cmd.env("GIT_TERMINAL_PROMPT", "0");

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn {}: {}", engine_desc.short_name, e))?;

    // Pipe the full prompt safely over stdin for Gemini CLI
    if uses_stdin_prompt {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt.as_bytes());
            let _ = stdin.flush();
            drop(stdin); // Send EOF so gemini-cli's readStdin() resolves
        }
    }

    // Wait with a 12-second timeout to prevent hanging on network stalls or 429 retries
    let start_time = std::time::Instant::now();
    let timeout = std::time::Duration::from_secs(12);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if start_time.elapsed() >= timeout {
                    let _ = child.kill();
                    break Err(format!("{} timed out generating commit message", engine_desc.short_name));
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(e) => break Err(format!("Failed to wait on {}: {}", engine_desc.short_name, e)),
        }
    }?;

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_end(&mut stdout_buf);
    }
    if let Some(mut err) = child.stderr.take() {
        let _ = err.read_to_end(&mut stderr_buf);
    }

    if !status.success() {
        let err = String::from_utf8_lossy(&stderr_buf);
        return Err(format!("{} exited with status {}: {}", engine_desc.short_name, status, err));
    }

    let stdout_str = String::from_utf8_lossy(&stdout_buf);
    let cleaned = clean_commit_output(&stdout_str);
    if !is_valid_commit_message(&cleaned) {
        return Err(format!("{} output failed commit validation: {}", engine_desc.short_name, cleaned));
    }

    Ok(cleaned)
}

pub fn synthesize_heuristic_commit_message(
    stat_str: &str,
    full_diff_str: &str,
    context_hint: Option<&str>,
) -> Result<String, String> {
    let (hint_ticket, hint_intent, hint_type) = context_hint
        .map(extract_commit_context)
        .unwrap_or((None, None, None));

    let lines: Vec<&str> = stat_str.lines().collect();
    let mut changed_files: Vec<String> = lines
        .iter()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("warning:") || trimmed.starts_with("error:") {
                return None;
            }
            let parts: Vec<&str> = trimmed.split('|').collect();
            if !parts.is_empty() {
                Some(parts[0].trim().to_string())
            } else {
                None
            }
        })
        .filter(|s| !s.is_empty() && !s.contains("changed,"))
        .collect();

    // If stat_str did not yield files (e.g. untracked changes), extract from full_diff_str
    if changed_files.is_empty() {
        for line in full_diff_str.lines() {
            if let Some(rest) = line.strip_prefix("+++ b/") {
                let p = rest.trim();
                if !p.is_empty() && !changed_files.contains(&p.to_string()) {
                    changed_files.push(p.to_string());
                }
            } else if let Some(rest) = line.strip_prefix("diff --git a/") {
                if let Some(space_idx) = rest.find(" b/") {
                    let p = &rest[..space_idx];
                    if !p.is_empty() && !changed_files.contains(&p.to_string()) {
                        changed_files.push(p.to_string());
                    }
                }
            }
        }
    }

    if changed_files.is_empty() {
        changed_files.push("workspace".to_string());
    }

    // Heuristic scope identification
    let scope = if let Some(first_file) = changed_files.first() {
        let path_parts: Vec<&str> = first_file.split('/').collect();
        if path_parts.len() > 1 {
            let part = path_parts[path_parts.len() - 2];
            if part.is_empty() || part == "." { "core".to_string() } else { part.to_string() }
        } else {
            path_parts[0]
                .split('.')
                .next()
                .unwrap_or("core")
                .to_string()
        }
    } else {
        "core".to_string()
    };

    let is_test = changed_files.iter().any(|f| f.contains("test"));
    let is_doc = changed_files.iter().any(|f| f.ends_with(".md") || f.contains("docs"));
    let commit_type = hint_type.unwrap_or_else(|| {
        if is_test {
            "test"
        } else if is_doc {
            "docs"
        } else if full_diff_str.contains("fix") || full_diff_str.contains("bug") || full_diff_str.contains("error") {
            "fix"
        } else if changed_files.iter().any(|f| f.contains("component") || f.contains("routes")) {
            "feat"
        } else {
            "chore"
        }
    });

    let file_summary = if changed_files.len() == 1 {
        format!("in {}", changed_files[0])
    } else if changed_files.len() <= 3 {
        format!("in {}", changed_files.join(", "))
    } else {
        format!("across {} files", changed_files.len())
    };

    let subject_action = if let Some(intent) = hint_intent {
        if let Some(ref t) = hint_ticket {
            if intent.contains(t.as_str()) {
                intent
            } else {
                format!("{} ({})", intent, t)
            }
        } else {
            intent
        }
    } else {
        format!("update implementation {}", file_summary)
    };

    let ticket_body = if let Some(ref t) = hint_ticket {
        format!("Story/Issue: {}\n\n", t)
    } else {
        String::new()
    };

    let commit_msg = format!(
        "{}({}): {}\n\n{}Summary of changes:\n{}",
        commit_type,
        scope,
        subject_action,
        ticket_body,
        changed_files
            .iter()
            .take(8)
            .map(|f| format!("- {}", f))
            .collect::<Vec<_>>()
            .join("\n")
    );

    Ok(commit_msg)
}

/// Generates an AI commit message based on staged (or unstaged) diff, enriched by optional chat/prompt context
#[tauri::command]
pub async fn git_generate_commit_message(
    state: tauri::State<'_, crate::AppState>,
    workspace_dir: String,
    context_hint: Option<String>,
) -> Result<String, String> {
    let active_engine = state
        .db
        .get_setting("active_cli_engine")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());

    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.exists() {
            return Err("Workspace directory does not exist".to_string());
        }
        let repo_root = resolve_git_workdir(&ws_path);

        // 1. Check staged diff first
        let staged_diff_out = run_git_command(&repo_root, &["diff", "--cached", "--stat"])?;
        let is_staged = staged_diff_out.status.success()
            && !String::from_utf8_lossy(&staged_diff_out.stdout).trim().is_empty();

        let mut stat_str = String::new();
        let mut full_diff_str = String::new();

        if is_staged {
            if let Ok(stat_res) = run_git_command(&repo_root, &["diff", "--cached", "--stat"]) {
                stat_str = String::from_utf8_lossy(&stat_res.stdout).trim().to_string();
            }
            if let Ok(diff_res) = run_git_diff_compat(&repo_root, &["--cached"], &[]) {
                full_diff_str = String::from_utf8_lossy(&diff_res.stdout).to_string();
            }
        } else {
            // Priority 1: Unstaged modifications against HEAD (only when HEAD exists)
            if has_git_head(&repo_root) {
                if let Ok(stat_res) = run_git_command(&repo_root, &["diff", "HEAD", "--stat"]) {
                    if stat_res.status.success() {
                        stat_str = String::from_utf8_lossy(&stat_res.stdout).trim().to_string();
                    }
                }
                if let Ok(diff_res) = run_git_diff_compat(&repo_root, &["HEAD"], &[]) {
                    if diff_res.status.success() {
                        full_diff_str = String::from_utf8_lossy(&diff_res.stdout).to_string();
                    }
                }
            }

            // Priority 2: If git diff HEAD failed or empty (e.g. unborn repo), fallback to plain git diff
            if full_diff_str.trim().is_empty() {
                if let Ok(diff_res) = run_git_diff_compat(&repo_root, &[], &[]) {
                    if diff_res.status.success() {
                        full_diff_str = String::from_utf8_lossy(&diff_res.stdout).to_string();
                    }
                }
                if let Ok(stat_res) = run_git_command(&repo_root, &["diff", "--stat"]) {
                    if stat_res.status.success() {
                        stat_str = String::from_utf8_lossy(&stat_res.stdout).trim().to_string();
                    }
                }
            }

            // Priority 3: Incorporate untracked files into diff so newly created files are analyzed by AI
            let status_res = match run_git_command(
                &repo_root,
                &["-c", "core.quotepath=false", "status", "--porcelain", "-uall"],
            ) {
                Ok(out) if out.status.success() => Ok(out),
                _ => run_git_command(&repo_root, &["status", "--porcelain", "-uall"]),
            };
            if let Ok(status_out) = status_res {
                if status_out.status.success() {
                    let status_str = String::from_utf8_lossy(&status_out.stdout);
                    for line in status_str.lines() {
                        if let Some(raw_path) = line.strip_prefix("?? ") {
                            let rel_path = unescape_git_path(raw_path);
                            if !rel_path.is_empty() {
                                let disk_path = repo_root.join(&rel_path);
                                if disk_path.is_file() {
                                    if let Ok(content) = std::fs::read_to_string(&disk_path) {
                                        let clean_content = content.replace("\r\n", "\n").replace('\r', "\n");
                                        let sample: Vec<&str> = clean_content.lines().take(40).collect();
                                        full_diff_str.push_str(&format!("\n--- /dev/null\n+++ b/{}\n@@ -0,0 +1,{} @@\n", rel_path, sample.len()));
                                        for l in sample {
                                            full_diff_str.push('+');
                                            full_diff_str.push_str(l);
                                            full_diff_str.push('\n');
                                        }
                                        if stat_str.is_empty() {
                                            stat_str.push_str(&format!(" {} | 1 +\n", rel_path));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // If diff is completely empty, check if there are any other git status items (e.g. empty files, mode changes)
        if full_diff_str.trim().is_empty() {
            let status_out = run_git_command(&repo_root, &["status", "--porcelain"])?;
            let status_str = String::from_utf8_lossy(&status_out.stdout).trim().to_string();
            if status_str.is_empty() {
                return Err("No changes detected in repository to generate commit message".to_string());
            }
            let (hint_ticket, hint_intent, _) = context_hint
                .as_deref()
                .map(extract_commit_context)
                .unwrap_or((None, None, None));
            let subject = if let Some(intent) = hint_intent {
                if let Some(ref t) = hint_ticket {
                    format!("chore: {} ({})", intent, t)
                } else {
                    format!("chore: {}", intent)
                }
            } else {
                "chore: update workspace files".to_string()
            };
            return Ok(format!(
                "{}\n\n- Updated:\n{}",
                subject,
                status_str
                    .lines()
                    .take(10)
                    .map(|l| format!("  - {}", l.trim()))
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
        }

        // Cap diff length to prevent prompt explosion
        if full_diff_str.len() > 8000 {
            full_diff_str.truncate(8000);
            full_diff_str.push_str("\n... [diff truncated]");
        }

        // 2. PRIMARY: Try calling the active CLI engine LLM for true generative understanding
        if let Ok(llm_msg) = generate_commit_message_with_llm_for_engine(
            &active_engine,
            &repo_root,
            &full_diff_str,
            context_hint.as_deref(),
        ) {
            if is_valid_commit_message(&llm_msg) {
                return Ok(llm_msg);
            }
        }

        // 3. FALLBACK: High-speed, resilient deterministic local heuristic engine
        synthesize_heuristic_commit_message(&stat_str, &full_diff_str, context_hint.as_deref())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_porcelain_v1_empty() {
        let (staged, unstaged) = parse_porcelain_v1("");
        assert!(staged.is_empty());
        assert!(unstaged.is_empty());
    }

    #[test]
    fn test_parse_porcelain_v1_staged_and_unstaged() {
        let sample = "M  src/lib.rs\n M src/main.rs\nMM src/both.rs\nA  src/new.rs\n?? src/untracked.txt\nD  src/deleted.rs\n D src/unstaged_del.rs\nR  src/old.rs -> src/renamed.rs\n";
        let (staged, unstaged) = parse_porcelain_v1(sample);

        // Staged
        assert_eq!(staged.len(), 5); // lib.rs (M), both.rs (M), new.rs (A), deleted.rs (D), renamed.rs (R)
        assert!(staged.iter().any(|i| i.path == "src/lib.rs" && i.status == "modified"));
        assert!(staged.iter().any(|i| i.path == "src/both.rs" && i.status == "modified"));
        assert!(staged.iter().any(|i| i.path == "src/new.rs" && i.status == "added"));
        assert!(staged.iter().any(|i| i.path == "src/deleted.rs" && i.status == "deleted"));
        assert!(staged.iter().any(|i| i.path == "src/renamed.rs" && i.status == "renamed"));

        // Unstaged
        assert_eq!(unstaged.len(), 4); // main.rs (M), both.rs (M), untracked.txt (untracked), unstaged_del.rs (D)
        assert!(unstaged.iter().any(|i| i.path == "src/main.rs" && i.status == "modified"));
        assert!(unstaged.iter().any(|i| i.path == "src/both.rs" && i.status == "modified"));
        assert!(unstaged.iter().any(|i| i.path == "src/untracked.txt" && i.status == "untracked"));
        assert!(unstaged.iter().any(|i| i.path == "src/unstaged_del.rs" && i.status == "deleted"));
    }

    #[test]
    fn test_parse_porcelain_v1_quotes_and_spaces() {
        let sample = "?? \"src/my folder/file with spaces.txt\"\nA  \"src/another space.rs\"\n";
        let (staged, unstaged) = parse_porcelain_v1(sample);

        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0].path, "src/another space.rs");
        assert_eq!(staged[0].status, "added");

        assert_eq!(unstaged.len(), 1);
        assert_eq!(unstaged[0].path, "src/my folder/file with spaces.txt");
        assert_eq!(unstaged[0].status, "untracked");
    }

    #[test]
    fn test_git_status_result_serialization() {
        let res = GitStatusResult {
            is_git_repo: true,
            repo_name: "test-repo".to_string(),
            active_branch: "main".to_string(),
            ahead: 2,
            behind: 1,
            staged: Vec::new(),
            unstaged: Vec::new(),
            repo_root: Some("C:\\repo".to_string()),
            error_kind: None,
            error_message: None,
        };
        let json = serde_json::to_string(&res).unwrap();
        assert!(json.contains("\"ahead\":2"));
        assert!(json.contains("\"behind\":1"));

        // Backward compatibility: when ahead/behind/repo_root/error fields missing from JSON, default cleanly
        let backward_json = r#"{"is_git_repo":true,"repo_name":"repo","active_branch":"main","staged":[],"unstaged":[]}"#;
        let parsed: GitStatusResult = serde_json::from_str(backward_json).unwrap();
        assert_eq!(parsed.ahead, 0);
        assert_eq!(parsed.behind, 0);
        assert!(parsed.repo_root.is_none());
        assert!(parsed.error_kind.is_none());
    }

    #[test]
    fn test_parse_porcelain_v1_typechange_and_octal_utf8() {
        let sample = "T  src/link.txt\n T src/mode.sh\n?? \"src/caf\\303\\251 notes.md\"\nR  \"old dir/a.rs\" -> \"new dir/b.rs\"\n";
        let (staged, unstaged) = parse_porcelain_v1(sample);

        assert!(staged.iter().any(|i| i.path == "src/link.txt" && i.status == "modified"));
        assert!(staged.iter().any(|i| i.path == "new dir/b.rs" && i.status == "renamed"));
        assert!(unstaged.iter().any(|i| i.path == "src/mode.sh" && i.status == "modified"));
        assert!(unstaged.iter().any(|i| i.path == "src/café notes.md" && i.status == "untracked"));
    }

    #[test]
    fn test_normalize_git_toplevel_path() {
        #[cfg(target_os = "windows")]
        {
            assert_eq!(
                normalize_git_toplevel_path("/c/AIFiles/gemini-desktop\n"),
                PathBuf::from("C:\\AIFiles\\gemini-desktop")
            );
            assert_eq!(
                normalize_git_toplevel_path("D:/Repos/app"),
                PathBuf::from("D:\\Repos\\app")
            );
        }
    }

    #[tokio::test]
    async fn test_git_unborn_repo_unstage_and_subdirectory_status() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_git_compat_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();

        let _ = run_git_command(&temp_dir, &["init"]);
        let _ = run_git_command(&temp_dir, &["config", "user.name", "Tester"]);
        let _ = run_git_command(&temp_dir, &["config", "user.email", "tester@example.com"]);

        // 1. Unborn repo (0 commits): stage and unstage should work without failing on missing HEAD
        let new_file = temp_dir.join("first.txt");
        std::fs::write(&new_file, "hello\n").unwrap();
        git_stage_file(temp_dir.to_string_lossy().to_string(), "first.txt".to_string())
            .await
            .unwrap();

        let status_staged = git_get_status(temp_dir.to_string_lossy().to_string()).await.unwrap();
        assert!(status_staged.is_git_repo);
        assert!(!status_staged.active_branch.is_empty());
        assert_eq!(status_staged.staged.len(), 1);
        assert_eq!(status_staged.staged[0].path, "first.txt");

        git_unstage_file(temp_dir.to_string_lossy().to_string(), "first.txt".to_string())
            .await
            .unwrap();
        assert!(new_file.exists(), "Unstaging on unborn repo must preserve working tree file");

        let status_unstaged = git_get_status(temp_dir.to_string_lossy().to_string()).await.unwrap();
        assert_eq!(status_unstaged.staged.len(), 0);
        assert_eq!(status_unstaged.unstaged.len(), 1);

        // 2. Commit and verify subdirectory workspace resolution (monorepo subfolder)
        git_commit(
            temp_dir.to_string_lossy().to_string(),
            "chore: init".to_string(),
            true,
        )
        .await
        .unwrap();

        let sub_dir = temp_dir.join("packages").join("web");
        std::fs::create_dir_all(&sub_dir).unwrap();
        std::fs::write(sub_dir.join("index.ts"), "export const x = 1;\n").unwrap();

        let sub_status = git_get_status(sub_dir.to_string_lossy().to_string()).await.unwrap();
        assert!(sub_status.is_git_repo);
        assert_eq!(sub_status.unstaged.len(), 1);
        assert_eq!(sub_status.unstaged[0].path, "packages/web/index.ts");

        // Staging & unstaging from the subdirectory workspace works cleanly
        git_stage_file(
            sub_dir.to_string_lossy().to_string(),
            "packages/web/index.ts".to_string(),
        )
        .await
        .unwrap();
        git_unstage_all(sub_dir.to_string_lossy().to_string())
            .await
            .unwrap();

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn test_git_pull_nonexistent_dir() {
        let result = git_pull("C:\\nonexistent_workspace_dir_12345".to_string()).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("does not exist"));
    }

    #[tokio::test]
    async fn test_git_push_nonexistent_dir() {
        let result = git_push("C:\\nonexistent_workspace_dir_12345".to_string(), false).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("does not exist"));
    }

    #[test]
    fn test_extract_commit_context_jira_ticket_and_intent() {
        let hint = "Please fix JWT token expiration on mobile safari (JIRA-104) @src/auth/jwt.ts";
        let (ticket, intent, commit_type) = extract_commit_context(hint);
        assert_eq!(ticket, Some("JIRA-104".to_string()));
        assert!(intent.is_some());
        let intent_str = intent.unwrap().to_lowercase();
        assert!(intent_str.contains("jwt token expiration"));
        assert_eq!(commit_type, Some("fix"));
    }

    #[test]
    fn test_extract_commit_context_github_issue() {
        let hint = "Story #42: Add pull and push options to git changes window";
        let (ticket, intent, commit_type) = extract_commit_context(hint);
        assert_eq!(ticket, Some("#42".to_string()));
        assert!(intent.is_some());
        assert_eq!(commit_type, Some("feat"));
    }

    #[test]
    fn test_extract_commit_context_empty() {
        let (ticket, intent, commit_type) = extract_commit_context("");
        assert!(ticket.is_none());
        assert!(intent.is_none());
        assert!(commit_type.is_none());
    }

    #[test]
    fn test_is_valid_commit_message() {
        // Valid Conventional Commits
        assert!(is_valid_commit_message("feat(git): add visual studio changes tool window"));
        assert!(is_valid_commit_message("fix: synchronize git status on turn completion"));
        assert!(is_valid_commit_message("chore(deps): update dependencies\n\n- Updated serde"));
        assert!(is_valid_commit_message("refactor: clean up process supervision"));
        assert!(is_valid_commit_message("docs(readme): update installation guide"));
        assert!(is_valid_commit_message("feat!: breaking change in model routing"));
        assert!(is_valid_commit_message("Add support for git staging and conventional commit generation"));

        // Invalid: empty or whitespace
        assert!(!is_valid_commit_message(""));
        assert!(!is_valid_commit_message("   \n\n  "));

        // Invalid: user's exact error message from Gemini model
        let user_err = "it appears that no git diff was included in your message, and direct shell execution is not enabled in this environment to retrieve git diff automatically";
        assert!(!is_valid_commit_message(user_err));

        // Invalid: other model refusals and missing diff apologies
        assert!(!is_valid_commit_message("I cannot generate a commit message because no diff was provided."));
        assert!(!is_valid_commit_message("Please provide the git diff so I can generate a commit message."));
        assert!(!is_valid_commit_message("As an AI, I do not have access to your local git repository."));
        assert!(!is_valid_commit_message("Error when talking to Gemini API"));

        // Invalid: conversational rambling with header over 100 characters
        let long_rambling = "In this commit we made several adjustments to the configuration files and refactored the entire system architecture across many different modules to support new features.";
        assert!(!is_valid_commit_message(long_rambling));
    }

    #[test]
    fn test_clean_commit_output_markdown_fences() {
        let raw = "```markdown\nfeat(git): add commit and push\n\n- Updated git.rs\n```";
        let cleaned = clean_commit_output(raw);
        assert_eq!(cleaned, "feat(git): add commit and push\n\n- Updated git.rs");

        let plain = "fix(auth): fix token validation";
        assert_eq!(clean_commit_output(plain), "fix(auth): fix token validation");
    }

    #[test]
    fn test_synthesize_heuristic_commit_message() {
        let stat = " src/lib/components/ChatView.svelte | 12 ++\n src-tauri/src/commands/git.rs | 45 +++++\n";
        let diff = "+ let isPulling = true;";
        let msg = synthesize_heuristic_commit_message(stat, diff, Some("Fix JIRA-99: add pull action")).unwrap();
        assert!(msg.starts_with("fix("));
        assert!(msg.contains("JIRA-99"));
        assert!(msg.contains("Summary of changes:"));
    }

    #[tokio::test]
    async fn test_git_undo_change_removes_untracked_and_added_file() {
        let temp_dir = std::env::temp_dir().join("gemini_git_undo_test_suite");
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();

        // Initialize temporary git repo
        let mut init_cmd = Command::new("git");
        init_cmd.args(&["init"])
            .current_dir(&temp_dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            init_cmd.creation_flags(0x08000000);
        }
        let _ = init_cmd.status();

        // Configure dummy user for committing
        let _ = run_git_command(&temp_dir, &["config", "user.name", "Tester"]);
        let _ = run_git_command(&temp_dir, &["config", "user.email", "tester@example.com"]);

        // Create initial committed file so HEAD exists
        let init_file = temp_dir.join("initial.txt");
        std::fs::write(&init_file, "initial\n").unwrap();
        let _ = run_git_command(&temp_dir, &["add", "initial.txt"]);
        let _ = run_git_command(&temp_dir, &["commit", "-m", "init"]);

        // 1. Test untracked file discard
        let untracked_file = temp_dir.join("untracked.txt");
        std::fs::write(&untracked_file, "hello untracked\n").unwrap();
        assert!(untracked_file.exists());

        let res = git_undo_change(temp_dir.to_string_lossy().to_string(), "untracked.txt".to_string(), true).await;
        assert!(res.is_ok());
        assert!(!untracked_file.exists());

        // 2. Test staged added file discard (NOT in HEAD, but staged!)
        let added_file = temp_dir.join("added.txt");
        std::fs::write(&added_file, "hello added\n").unwrap();
        let _ = run_git_command(&temp_dir, &["add", "added.txt"]);

        // Notice is_untracked is false because it's staged as 'A'
        let res_added = git_undo_change(temp_dir.to_string_lossy().to_string(), "added.txt".to_string(), false).await;
        assert!(res_added.is_ok());
        assert!(!added_file.exists());

        // 3. Test modified committed file restore
        std::fs::write(&init_file, "modified content\n").unwrap();
        let res_mod = git_undo_change(temp_dir.to_string_lossy().to_string(), "initial.txt".to_string(), false).await;
        assert!(res_mod.is_ok());
        assert_eq!(std::fs::read_to_string(&init_file).unwrap().replace("\r\n", "\n"), "initial\n");

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn test_git_init_repo_and_file_diff_binary_and_text() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_git_init_diff_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        let ws = temp_dir.to_string_lossy().to_string();

        // 1. Non-git directory returns clean is_git_repo=false without error_kind
        let non_git = git_get_status(ws.clone()).await.unwrap();
        assert!(!non_git.is_git_repo);
        assert!(non_git.error_kind.is_none());

        // 2. git_init_repo initializes the workspace cleanly
        git_init_repo(ws.clone()).await.unwrap();
        let _ = run_git_command(&temp_dir, &["config", "user.name", "Tester"]);
        let _ = run_git_command(&temp_dir, &["config", "user.email", "tester@example.com"]);

        let after_init = git_get_status(ws.clone()).await.unwrap();
        assert!(after_init.is_git_repo);
        assert!(!after_init.active_branch.is_empty());

        // 3. Untracked binary file diff returns binary notice instead of empty file diff
        let bin_file = temp_dir.join("logo.png");
        std::fs::write(&bin_file, &[0x89, 0x50, 0x4E, 0x47, 0x00, 0x01, 0x02]).unwrap();
        let bin_diff = git_get_file_diff(ws.clone(), "logo.png".to_string(), false)
            .await
            .unwrap();
        assert_eq!(bin_diff.status, "created");
        assert!(bin_diff.diff_text.contains("Binary file created"));

        // 4. Untracked text file diff shows additions & created status
        let txt_file = temp_dir.join("notes.txt");
        std::fs::write(&txt_file, "line 1\nline 2\n").unwrap();
        let txt_diff = git_get_file_diff(ws.clone(), "notes.txt".to_string(), false)
            .await
            .unwrap();
        assert_eq!(txt_diff.status, "created");
        assert_eq!(txt_diff.additions, 2);

        // 5. Commit notes.txt, modify it, and inspect tracked diff + undo_all
        let _ = std::fs::remove_file(&bin_file);
        git_commit(ws.clone(), "feat: add notes".to_string(), true)
            .await
            .unwrap();
        std::fs::write(&txt_file, "line 1\nline 2 updated\n").unwrap();

        let mod_diff = git_get_file_diff(ws.clone(), "notes.txt".to_string(), false)
            .await
            .unwrap();
        assert_eq!(mod_diff.status, "modified");
        assert!(mod_diff.additions >= 1 && mod_diff.deletions >= 1);

        git_undo_all(ws).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(&txt_file).unwrap().replace("\r\n", "\n"),
            "line 1\nline 2\n"
        );

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_build_agy_commit_print_args_flags_and_truncation() {
        let short_args = build_agy_commit_print_args("Summarize diff");
        assert!(short_args.contains(&"--disable-slash-commands".to_string()));
        assert!(short_args.windows(2).any(|w| w == ["--print-timeout", "10s"]));
        assert!(short_args.windows(2).any(|w| w == ["--output-format", "text"]));
        assert_eq!(short_args[0], "-p");
        assert_eq!(short_args[1], "Summarize diff");

        let unicode_prompt = "🎉".repeat(2000); // 8000 bytes
        let long_args = build_agy_commit_print_args(&unicode_prompt);
        assert!(long_args[1].ends_with("\n... [diff truncated]"));
        assert!(long_args[1].len() < 6050);
    }

    #[tokio::test]
    async fn test_git_undo_change_rejects_path_traversal() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_git_undo_guard_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let res = git_undo_change(
            temp_dir.to_string_lossy().to_string(),
            "../outside.txt".to_string(),
            true,
        )
        .await;
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("Invalid repository-relative path"));
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_parse_porcelain_branch_line_variants() {
        assert_eq!(
            parse_porcelain_branch_line("## main"),
            Some((Some("main".to_string()), 0, 0))
        );
        assert_eq!(
            parse_porcelain_branch_line("## No commits yet on master"),
            Some((Some("master".to_string()), 0, 0))
        );
        assert_eq!(
            parse_porcelain_branch_line("## Initial commit on main"),
            Some((Some("main".to_string()), 0, 0))
        );
        assert_eq!(
            parse_porcelain_branch_line("## feat/perf...origin/feat/perf [ahead 2, behind 3]"),
            Some((Some("feat/perf".to_string()), 2, 3))
        );
        assert_eq!(
            parse_porcelain_branch_line("## main...origin/main [ahead 4]"),
            Some((Some("main".to_string()), 4, 0))
        );
        assert_eq!(
            parse_porcelain_branch_line("## main...origin/main [gone]"),
            Some((Some("main".to_string()), 0, 0))
        );
        assert_eq!(
            parse_porcelain_branch_line("## HEAD (no branch)"),
            Some((None, 0, 0))
        );
    }

    #[test]
    fn test_count_unified_diff_changes_preserves_double_prefix_lines() {
        let diff = "\
diff --git a/query.sql b/query.sql
index 111..222 100644
--- a/query.sql
+++ b/query.sql
@@ -1,3 +1,3 @@
--- old sql comment
---flag-removed
+++added-with-plus
+++ new sql comment
 keep line
";
        let (adds, dels, is_new, is_deleted) = count_unified_diff_changes(diff);
        assert_eq!(adds, 2);
        assert_eq!(dels, 2);
        assert!(!is_new);
        assert!(!is_deleted);
    }

    #[test]
    fn test_parse_akbo_check_report_parses_object_and_array() {
        let obj_json = serde_json::json!({
            "success": false,
            "filesChecked": 3,
            "violations": {
                "src/main.rs": [
                    {
                        "id": "DEV-RUST-001",
                        "title": "No unwrap in commands",
                        "rule": "Avoid unwrap()",
                        "severity": "block"
                    }
                ]
            },
            "warnings": {
                "src/ui.svelte": [
                    {
                        "ruleId": "DEV-SVELTE-001",
                        "title": "Runes only",
                        "message": "Prefer $state"
                    }
                ]
            }
        });
        let (count, issues) = parse_akbo_check_report(&obj_json);
        assert_eq!(count, 3);
        assert_eq!(issues.len(), 2);
        assert!(issues.iter().any(|i| i.file == "src/main.rs" && i.rule_id == "DEV-RUST-001" && i.severity == "block"));
        assert!(issues.iter().any(|i| i.file == "src/ui.svelte" && i.rule_id == "DEV-SVELTE-001" && i.severity == "warn"));
    }
}

/// Counts added/deleted lines and mode flags in a unified diff while treating
/// hunk body lines starting with `--` or `++` (`---...` / `+++...`) as real changes.
pub fn count_unified_diff_changes(diff_str: &str) -> (usize, usize, bool, bool) {
    let mut additions = 0usize;
    let mut deletions = 0usize;
    let mut is_new = false;
    let mut is_deleted = false;
    let mut in_hunk = false;
    let mut at_file_header = true;
    let mut old_remaining: Option<usize> = Some(0);
    let mut new_remaining: Option<usize> = Some(0);

    let parse_count = |spec: &str| -> usize {
        if let Some((_, count_str)) = spec.split_once(',') {
            count_str.parse::<usize>().unwrap_or(1)
        } else {
            1
        }
    };

    for line in diff_str.lines() {
        if line.starts_with("diff --git") {
            in_hunk = false;
            at_file_header = true;
            old_remaining = Some(0);
            new_remaining = Some(0);
            continue;
        }
        if line.starts_with("\\ No newline at end of file") {
            continue;
        }

        let in_active_hunk = in_hunk
            && (old_remaining.is_none_or(|r| r > 0) || new_remaining.is_none_or(|r| r > 0));
        if !in_active_hunk {
            if line.starts_with("deleted file mode") {
                is_deleted = true;
                at_file_header = true;
                in_hunk = false;
                continue;
            }
            if line.starts_with("new file mode") {
                is_new = true;
                at_file_header = true;
                in_hunk = false;
                continue;
            }
            if line.starts_with("index ")
                || line.starts_with("similarity index")
                || line.starts_with("rename from")
                || line.starts_with("rename to")
            {
                at_file_header = true;
                in_hunk = false;
                continue;
            }
            if (line == "---" || line.starts_with("--- ")) && (at_file_header || in_hunk) {
                at_file_header = true;
                in_hunk = false;
                continue;
            }
            if (line == "+++" || line.starts_with("+++ ")) && at_file_header {
                at_file_header = false;
                continue;
            }
        }

        if let Some(after_at) = line.strip_prefix("@@ -") {
            if let Some(end_idx) = after_at.find(" @@") {
                let range_part = &after_at[..end_idx];
                if let Some((old_spec, new_spec)) = range_part.split_once(" +") {
                    old_remaining = Some(parse_count(old_spec));
                    new_remaining = Some(parse_count(new_spec));
                } else {
                    old_remaining = None;
                    new_remaining = None;
                }
            } else {
                old_remaining = None;
                new_remaining = None;
            }
            in_hunk = true;
            at_file_header = false;
            continue;
        }

        at_file_header = false;
        if line.starts_with('+') {
            additions += 1;
            if let Some(ref mut r) = new_remaining {
                *r = r.saturating_sub(1);
            }
        } else if line.starts_with('-') {
            deletions += 1;
            if let Some(ref mut r) = old_remaining {
                *r = r.saturating_sub(1);
            }
        } else if line.starts_with(' ') {
            if let Some(ref mut r) = old_remaining {
                *r = r.saturating_sub(1);
            }
            if let Some(ref mut r) = new_remaining {
                *r = r.saturating_sub(1);
            }
        }
    }

    (additions, deletions, is_new, is_deleted)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPreflightAkboIssue {
    pub file: String,
    pub rule_id: String,
    pub title: String,
    pub severity: String,
    pub matched_rule: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPreflightReport {
    pub passed: bool,
    pub scanner_secrets: String,
    pub akbo_available: bool,
    pub akbo_checked_files: usize,
    pub secret_findings: Vec<crate::commands::power_tools::SecretFinding>,
    pub akbo_violations: Vec<GitPreflightAkboIssue>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffReviewReport {
    pub review_markdown: String,
    pub files_reviewed: Vec<String>,
    pub used_akbo_invariants: bool,
    pub duration_ms: u64,
    pub engine: String,
    pub model: String,
}

fn push_akbo_issue_entry(
    out: &mut Vec<GitPreflightAkboIssue>,
    default_file: &str,
    default_severity: &str,
    item: &serde_json::Value,
) {
    let file = item
        .get("file")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_file)
        .to_string();
    let rule_id = item
        .get("ruleId")
        .or_else(|| item.get("invariantId"))
        .or_else(|| item.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("AKBO")
        .to_string();
    let title = item
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or(&rule_id)
        .to_string();
    let severity = item
        .get("severity")
        .and_then(|v| v.as_str())
        .unwrap_or(default_severity)
        .to_string();
    let matched_rule = item
        .get("message")
        .or_else(|| item.get("rule"))
        .or_else(|| item.get("matched_pattern"))
        .or_else(|| item.get("pattern"))
        .or_else(|| item.get("reason"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    out.push(GitPreflightAkboIssue {
        file,
        rule_id,
        title,
        severity,
        matched_rule,
    });
}

pub fn parse_akbo_check_report(val: &serde_json::Value) -> (usize, Vec<GitPreflightAkboIssue>) {
    let files_checked = val
        .get("filesChecked")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let mut issues = Vec::new();
    for (key, default_sev) in [("violations", "block"), ("warnings", "warn")] {
        if let Some(section) = val.get(key) {
            if let Some(map) = section.as_object() {
                for (file_key, entries) in map {
                    if let Some(arr) = entries.as_array() {
                        for item in arr {
                            push_akbo_issue_entry(&mut issues, file_key, default_sev, item);
                        }
                    } else if entries.is_object() {
                        push_akbo_issue_entry(&mut issues, file_key, default_sev, entries);
                    }
                }
            } else if let Some(arr) = section.as_array() {
                for item in arr {
                    push_akbo_issue_entry(&mut issues, "", default_sev, item);
                }
            }
        }
    }
    (files_checked, issues)
}

fn collect_untracked_diff_preview(repo_root: &Path, max_files: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Ok(ls) = run_git_command(repo_root, &["ls-files", "--others", "--exclude-standard"]) {
        if ls.status.success() {
            for rel_line in String::from_utf8_lossy(&ls.stdout).lines().take(max_files) {
                let rel = rel_line.trim();
                if rel.is_empty() {
                    continue;
                }
                let full = repo_root.join(rel);
                if let Ok(meta) = std::fs::metadata(&full) {
                    if meta.is_file() && meta.len() <= 256 * 1024 {
                        if let Ok(bytes) = std::fs::read(&full) {
                            if !is_binary_content(&bytes) {
                                out.push((
                                    rel.to_string(),
                                    String::from_utf8_lossy(&bytes).to_string(),
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

fn collect_git_diff_for_review(repo_root: &Path) -> Result<(String, Vec<String>, bool), String> {
    let staged_names_out = run_git_command(repo_root, &["diff", "--cached", "--name-only"])?;
    let staged_files: Vec<String> = if staged_names_out.status.success() {
        String::from_utf8_lossy(&staged_names_out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    } else {
        Vec::new()
    };

    if !staged_files.is_empty() {
        let diff_out = run_git_command(repo_root, &["diff", "--cached", "--no-color"])?;
        let diff_text = String::from_utf8_lossy(&diff_out.stdout).to_string();
        if !diff_text.trim().is_empty() {
            return Ok((diff_text, staged_files, true));
        }
    }

    let mut files: Vec<String> = Vec::new();
    if let Ok(unstaged_names) = run_git_command(repo_root, &["diff", "--name-only"]) {
        if unstaged_names.status.success() {
            for line in String::from_utf8_lossy(&unstaged_names.stdout).lines() {
                let s = line.trim().to_string();
                if !s.is_empty() && !files.contains(&s) {
                    files.push(s);
                }
            }
        }
    }

    let mut combined_diff = String::new();
    if let Ok(diff_out) = run_git_command(repo_root, &["diff", "--no-color"]) {
        if diff_out.status.success() {
            combined_diff.push_str(&String::from_utf8_lossy(&diff_out.stdout));
        }
    }

    let untracked = collect_untracked_diff_preview(repo_root, 5);
    for (rel, body) in untracked {
        if !files.contains(&rel) {
            files.push(rel.clone());
        }
        combined_diff.push_str(&format!("\n--- /dev/null\n+++ b/{}\n", rel));
        for line in body.lines().take(120) {
            combined_diff.push('+');
            combined_diff.push_str(line);
            combined_diff.push('\n');
        }
    }

    if combined_diff.trim().is_empty() {
        return Err("No staged or working-tree diff found to review.".to_string());
    }

    Ok((combined_diff, files, false))
}

#[tauri::command]
pub async fn git_preflight_guard(
    state: tauri::State<'_, crate::AppState>,
    workspace_dir: String,
) -> Result<GitPreflightReport, String> {
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.is_dir() {
            return Err(format!("Workspace directory does not exist: {}", workspace_dir));
        }
        let repo_root = resolve_git_workdir(&ws_path);

        let staged_files: Vec<String> = run_git_command(&repo_root, &["diff", "--cached", "--name-only"])
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let (secret_findings, scanner_secrets) = if !staged_files.is_empty() {
            if let Some(gl_findings) =
                crate::commands::power_tools::run_gitleaks_staged_scan(Some(job_assigner), &repo_root)
            {
                (gl_findings, "gitleaks (staged)".to_string())
            } else {
                let staged_diff = run_git_command(&repo_root, &["diff", "--cached", "--no-color"])
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                    .unwrap_or_default();
                let findings = crate::commands::power_tools::scan_text_for_builtin_secrets(
                    "<staged-diff>",
                    &staged_diff,
                    true,
                );
                (findings, "builtin (staged)".to_string())
            }
        } else {
            let working_diff = run_git_command(&repo_root, &["diff", "--no-color"])
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            let mut findings = crate::commands::power_tools::scan_text_for_builtin_secrets(
                "<working-tree-diff>",
                &working_diff,
                true,
            );
            for (rel, body) in collect_untracked_diff_preview(&repo_root, 12) {
                findings.extend(crate::commands::power_tools::scan_text_for_builtin_secrets(
                    &rel,
                    &body,
                    false,
                ));
            }
            (findings, "builtin (working tree)".to_string())
        };

        let mut akbo_available = false;
        let mut akbo_checked_files = 0usize;
        let mut akbo_violations = Vec::new();
        if let Ok(runner) = crate::commands::headless_ai::resolve_akbo_runner() {
            akbo_available = true;
            if !staged_files.is_empty() {
                let cmd = runner.build_command(&["check", "--staged", "-j"], &repo_root);
                if let Ok(exec) = crate::commands::headless_ai::run_command_supervised(
                    Some(job_assigner),
                    cmd,
                    None,
                    std::time::Duration::from_secs(20),
                    "akbo check",
                ) {
                    if let Some(json_val) =
                        crate::commands::headless_ai::extract_json_value_from_text(&exec.stdout)
                    {
                        let (checked, issues) = parse_akbo_check_report(&json_val);
                        akbo_checked_files = checked;
                        akbo_violations = issues;
                    }
                }
            }
        }

        let blocking_akbo = akbo_violations
            .iter()
            .filter(|v| !v.severity.eq_ignore_ascii_case("warn"))
            .count();
        let passed = secret_findings.is_empty() && blocking_akbo == 0;

        let summary = if passed {
            if staged_files.is_empty() && akbo_available {
                format!(
                    "Pre-commit guard passed ({}: 0 secrets). Stage files to include AKBO AST invariant checks.",
                    scanner_secrets
                )
            } else if akbo_available {
                format!(
                    "Pre-commit guard passed (0 secrets via {}; {} file(s) verified by AKBO).",
                    scanner_secrets, akbo_checked_files
                )
            } else {
                format!("Pre-commit guard passed (0 secrets via {}).", scanner_secrets)
            }
        } else {
            format!(
                "Guard flagged {} secret finding(s) and {} AKBO issue(s).",
                secret_findings.len(),
                akbo_violations.len()
            )
        };

        Ok(GitPreflightReport {
            passed,
            scanner_secrets,
            akbo_available,
            akbo_checked_files,
            secret_findings,
            akbo_violations,
            summary,
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[tauri::command]
pub async fn git_review_diff_with_ai(
    state: tauri::State<'_, crate::AppState>,
    workspace_dir: String,
) -> Result<GitDiffReviewReport, String> {
    let cfg = crate::commands::headless_ai::prepare_headless_run_config(
        &state.db,
        Some("fast"),
        None,
    )?;
    let job_assigner = state.supervisor.job_assigner();
    tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let ws_path = PathBuf::from(&workspace_dir);
        if !ws_path.is_dir() {
            return Err(format!("Workspace directory does not exist: {}", workspace_dir));
        }
        let repo_root = resolve_git_workdir(&ws_path);
        let (diff_raw, changed_files, is_staged) = collect_git_diff_for_review(&repo_root)?;
        let bounded_diff = crate::commands::headless_ai::truncate_with_notice(
            &diff_raw,
            14_000,
            "\n... [truncated for token efficiency]",
        );

        let mut invariants_context = String::new();
        let mut used_akbo_invariants = false;
        if let Ok(runner) = crate::commands::headless_ai::resolve_akbo_runner() {
            let mut seen_blocks = std::collections::HashSet::new();
            for file in changed_files.iter().take(5) {
                let cmd = runner.build_command(
                    &["invariants", "-f", file, "--brief", "--raw"],
                    &repo_root,
                );
                if let Ok(exec) = crate::commands::headless_ai::run_command_supervised(
                    Some(job_assigner),
                    cmd,
                    None,
                    std::time::Duration::from_secs(12),
                    "akbo invariants",
                ) {
                    let text = exec.stdout.trim();
                    if !text.is_empty() && seen_blocks.insert(text.to_string()) {
                        if !invariants_context.is_empty() {
                            invariants_context.push_str("\n---\n");
                        }
                        invariants_context.push_str(text);
                        used_akbo_invariants = true;
                        if invariants_context.chars().count() >= 3_500 {
                            break;
                        }
                    }
                }
            }
        }
        let bounded_invariants = if invariants_context.is_empty() {
            "(None found for changed files)".to_string()
        } else {
            crate::commands::headless_ai::truncate_with_notice(
                &invariants_context,
                3_500,
                "\n... [truncated for token efficiency]",
            )
        };

        let scope_label = if is_staged { "Staged Git Diff" } else { "Working Tree Diff" };
        let prompt = format!(
            "You are a concise, high-signal senior code reviewer. Perform a single-turn review of the following {} without running any tools.\n\n\
            Changed files ({}): {}\n\n\
            Active Repository Invariants (from AKBO):\n{}\n\n\
            Diff:\n```diff\n{}\n```\n\n\
            Output concise Markdown grouped ONLY under:\n\
            - **Bugs & Edge Cases**\n\
            - **Security & Resource Safety**\n\
            - **Convention & Invariant Checks**\n\n\
            Rules: cite exact filenames and symbols you observe in the diff; keep total output under 12 bullet points; if a section has no issues write `- None found.`.",
            scope_label,
            changed_files.len(),
            changed_files.iter().take(12).cloned().collect::<Vec<_>>().join(", "),
            bounded_invariants,
            bounded_diff
        );

        let out = crate::commands::headless_ai::execute_single_turn_headless_prompt(
            cfg,
            Some(job_assigner),
            &repo_root,
            &prompt,
            std::time::Duration::from_secs(60),
        )?;
        let review_markdown =
            crate::commands::headless_ai::unwrap_headless_response_text(&out.exec)?;

        Ok(GitDiffReviewReport {
            review_markdown,
            files_reviewed: changed_files,
            used_akbo_invariants,
            duration_ms: started.elapsed().as_millis() as u64,
            engine: out.engine_id,
            model: out.model_used,
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}
