use crate::process_manager::ProcessSupervisor;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalCommandResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub duration_ms: u64,
}

#[tauri::command]
pub async fn run_terminal_command(
    command: String,
    workspace_path: Option<String>,
) -> Result<TerminalCommandResult, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Ok(TerminalCommandResult {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: 0,
            duration_ms: 0,
        });
    }

    let start = std::time::Instant::now();
    let ws_clone = workspace_path.clone();

    let (safe_cwd, env_overrides, updated_path) = tokio::task::spawn_blocking(move || {
        let mut updated_path: Option<std::ffi::OsString> = None;
        if let Ok(current_path) = std::env::var("PATH") {
            let mut path_dirs: Vec<PathBuf> = Vec::new();
            if let Some(agy_bin) = crate::process_manager::find_agy_executable() {
                if let Some(agy_dir) = agy_bin.parent() {
                    path_dirs.push(agy_dir.to_path_buf());
                }
            }
            if let Some(gemini_bin) = crate::process_manager::find_gemini_executable() {
                if let Some(gemini_dir) = gemini_bin.parent() {
                    path_dirs.push(gemini_dir.to_path_buf());
                }
            }
            if !path_dirs.is_empty() {
                let combined = path_dirs.into_iter().chain(std::env::split_paths(&current_path));
                if let Ok(new_path) = std::env::join_paths(combined) {
                    updated_path = Some(new_path);
                }
            }
        }

        let mut env_overrides: Vec<(String, String)> = Vec::new();
        let safe_cwd = if let Some(ref wp) = ws_clone {
            let p = PathBuf::from(wp);
            if p.is_dir() {
                let dot_env = p.join(".env");
                if dot_env.is_file() {
                    env_overrides.extend(ProcessSupervisor::parse_dotenv_file(&dot_env));
                }
                let dot_env_local = p.join(".env.local");
                if dot_env_local.is_file() {
                    env_overrides.extend(ProcessSupervisor::parse_dotenv_file(&dot_env_local));
                }
                p
            } else {
                ProcessSupervisor::fallback_safe_dir()
            }
        } else {
            ProcessSupervisor::fallback_safe_dir()
        };

        (safe_cwd, env_overrides, updated_path)
    })
    .await
    .map_err(|e| format!("Failed to prepare terminal environment: {}", e))?;

    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = tokio::process::Command::new("powershell.exe");
        c.arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-Command")
            .arg(trimmed);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(trimmed);
        c
    };

    if let Some(new_path) = updated_path {
        cmd.env("PATH", new_path);
    }
    if !env_overrides.is_empty() {
        cmd.envs(env_overrides);
    }
    cmd.current_dir(&safe_cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    crate::process_manager::hide_tokio_window(&mut cmd);

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to execute command: {}", e))?;

    const TERMINAL_TIMEOUT_SECS: u64 = 120;
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(TERMINAL_TIMEOUT_SECS),
        child.wait_with_output(),
    )
    .await
    .map_err(|_| {
        format!(
            "Command timed out after {} seconds and was terminated",
            TERMINAL_TIMEOUT_SECS
        )
    })?
    .map_err(|e| format!("Failed to execute command: {}", e))?;

    let duration_ms = start.elapsed().as_millis() as u64;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let exit_code = output.status.code().unwrap_or(-1);

    Ok(TerminalCommandResult {
        stdout,
        stderr,
        exit_code,
        duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_terminal_command_dotenv_injection() {
        let temp_dir = std::env::temp_dir().join(format!("gemini_test_term_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let dot_env = temp_dir.join(".env");
        std::fs::write(&dot_env, "CUSTOM_TEST_ENV=SecretAlphaValue123\n").unwrap();

        let ws_str = temp_dir.to_string_lossy().to_string();
        let cmd_str = if cfg!(target_os = "windows") {
            "Write-Output $env:CUSTOM_TEST_ENV".to_string()
        } else {
            "echo $CUSTOM_TEST_ENV".to_string()
        };

        let res = run_terminal_command(cmd_str, Some(ws_str)).await.expect("run_terminal_command failed");
        assert_eq!(res.exit_code, 0);
        assert!(res.stdout.contains("SecretAlphaValue123"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
