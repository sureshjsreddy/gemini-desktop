use serde::{Deserialize, Serialize};
use crate::acp_client::{handle_acp_line, StreamChunkPayload};
use crate::commands::AppState;
use crate::database::Message;
use chrono::Utc;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Inspects prompt for git context tokens (@git:diff, @git:staged, @git:status)
/// and resolves real working tree git output if workspace_path is a git repository.
pub fn resolve_git_context(prompt: &str, workspace_path: Option<&std::path::Path>) -> String {
    if !prompt.contains("@git:diff") && !prompt.contains("@git:staged") && !prompt.contains("@git:status") {
        return prompt.to_string();
    }

    let mut expanded = prompt.to_string();

    let run_git = |args: &[&str]| -> Option<String> {
        let ws = workspace_path?;
        if !ws.exists() {
            return None;
        }
        let repo_root = crate::commands::git::resolve_git_workdir(ws);
        let out = crate::commands::git::run_git_command(&repo_root, args).ok()?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Some(s)
        } else {
            None
        }
    };

    if expanded.contains("@git:diff") {
        let diff_content = match run_git(&["diff"]) {
            Some(d) if !d.is_empty() => format!("\n```diff\n{}\n```", d),
            Some(_) => "\n*(Working tree clean - no unstaged changes)*".to_string(),
            None => "\n*(Git diff unavailable or not a git repository)*".to_string(),
        };
        expanded = expanded.replace("@git:diff", &format!("\n[Context: Git Diff]{}\n", diff_content));
    }

    if expanded.contains("@git:staged") {
        let staged_content = match run_git(&["diff", "--cached"]) {
            Some(d) if !d.is_empty() => format!("\n```diff\n{}\n```", d),
            Some(_) => "\n*(No changes staged for commit)*".to_string(),
            None => "\n*(Git staged diff unavailable or not a git repository)*".to_string(),
        };
        expanded = expanded.replace("@git:staged", &format!("\n[Context: Git Staged Diff]{}\n", staged_content));
    }

    if expanded.contains("@git:status") {
        let status_content = match run_git(&["status", "--short", "--branch"]) {
            Some(s) if !s.is_empty() => format!("\n```text\n{}\n```", s),
            Some(_) => "\n*(Clean working tree)*".to_string(),
            None => "\n*(Git status unavailable or not a git repository)*".to_string(),
        };
        expanded = expanded.replace("@git:status", &format!("\n[Context: Git Status]{}\n", status_content));
    }

    expanded.trim().to_string()
}

/// Splits comma, semicolon, or newline separated directory strings into trimmed entries.
pub fn parse_additional_dirs(raw: Option<&str>) -> Vec<String> {
    crate::engines::parse_additional_dirs(raw)
}

struct AcpSessionCreateCtx<'a> {
    active_engine: &'a str,
    ws_path_str: &'a str,
    active_mcp_servers: &'a [serde_json::Value],
    eager_mcp_servers: &'a [String],
    supports_additional_dirs: bool,
    additional_dirs: Option<&'a str>,
    supports_system_prompt_append: bool,
    system_prompt_text: Option<&'a str>,
}

async fn create_new_acp_session(
    state: &AppState,
    local_session_id: &str,
    ctx: &AcpSessionCreateCtx<'_>,
) -> Result<(String, serde_json::Value), String> {
    let mut new_session_map = serde_json::Map::new();
    new_session_map.insert(
        "cwd".to_string(),
        serde_json::Value::String(ctx.ws_path_str.to_string()),
    );
    new_session_map.insert(
        "mcpServers".to_string(),
        serde_json::Value::Array(ctx.active_mcp_servers.to_vec()),
    );

    let parsed_dirs = parse_additional_dirs(ctx.additional_dirs);
    if ctx.supports_additional_dirs && !parsed_dirs.is_empty() {
        new_session_map.insert(
            "additionalDirectories".to_string(),
            serde_json::Value::Array(parsed_dirs.into_iter().map(serde_json::Value::String).collect()),
        );
    }

    let sys_prompt_opt = if ctx.supports_system_prompt_append {
        ctx.system_prompt_text
    } else {
        None
    };
    let eager_list = if ctx.active_engine.eq_ignore_ascii_case("agy") {
        ctx.eager_mcp_servers
    } else {
        &[]
    };
    if let Some(meta_val) = crate::commands::mcp::build_agy_acp_session_meta(sys_prompt_opt, eager_list) {
        new_session_map.insert("_meta".to_string(), meta_val);
    }

    let res = state
        .acp_session
        .send_request_with_response("session/new", serde_json::Value::Object(new_session_map))
        .await?;

    let assigned_id = res
        .get("sessionId")
        .and_then(|s| s.as_str())
        .ok_or_else(|| "ACP agent did not return a sessionId from session/new".to_string())?
        .to_string();

    state
        .acp_session
        .register_session_mapping(local_session_id, &assigned_id);
    let _ = state
        .db
        .update_session_acp_binding(local_session_id, Some(&assigned_id), Some(ctx.active_engine));

    Ok((assigned_id, res))
}

async fn apply_session_model_and_mode(
    acp_session: &crate::acp_client::AcpSession,
    acp_session_id: &str,
    model: &str,
    acp_mode_opt: Option<&str>,
) -> Result<(), String> {
    if model != "auto" && !model.is_empty() {
        let set_model_params = serde_json::json!({
            "sessionId": acp_session_id,
            "modelId": model
        });
        if let Err(err) = acp_session
            .send_request_with_response("session/set_model", set_model_params)
            .await
        {
            if err.contains("-32002") {
                return Err(err);
            }
            eprintln!("[ACP] session/set_model warning: {}", err);
        }
    }

    if let Some(acp_mode_id) = acp_mode_opt {
        let set_mode_params = serde_json::json!({
            "sessionId": acp_session_id,
            "modeId": acp_mode_id
        });
        if let Err(err) = acp_session
            .send_request_with_response("session/set_mode", set_mode_params)
            .await
        {
            if err.contains("-32002") {
                return Err(err);
            }
            eprintln!("[ACP] session/set_mode warning: {}", err);
        }
    }

    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptAttachment {
    pub path: String,
    pub mime_type: Option<String>,
    pub name: Option<String>,
}

fn parse_u32_be(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn parse_u16_le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

fn parse_u16_be(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

fn is_valid_heif_ftyp(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let box_size = parse_u32_be(&bytes[0..4]) as usize;
    let end = if box_size >= 12 {
        box_size.min(bytes.len())
    } else {
        bytes.len()
    };
    let is_heif_brand = |b: &[u8]| {
        matches!(
            b,
            b"heic"
                | b"heix"
                | b"hevc"
                | b"hevx"
                | b"heim"
                | b"heis"
                | b"hevm"
                | b"hevs"
                | b"mif1"
                | b"msf1"
        )
    };
    if is_heif_brand(&bytes[8..12]) {
        return true;
    }
    let mut offset = 16usize;
    while offset + 4 <= end {
        if is_heif_brand(&bytes[offset..offset + 4]) {
            return true;
        }
        offset += 4;
    }
    false
}

/// Inspects encoded image headers (PNG, JPEG, GIF, WebP, HEIC/HEIF) without external image crates,
/// rejecting truncated headers or dimensions exceeding `max_dim` (aligned with agy 1.5.21's 32,768px cap).
/// For HEIC/HEIF (aligned with agy 1.6.5+), validates the ISO-BMFF `ftyp` container brand and returns `(0, 0)`.
pub fn check_image_dimensions_within_limit(
    bytes: &[u8],
    mime: &str,
    max_dim: u32,
) -> Result<(u32, u32), String> {
    if bytes.len() < 10 {
        return Err("Image file is truncated or too small".to_string());
    }

    if mime == "image/heic" || mime == "image/heif" || is_valid_heif_ftyp(bytes) {
        if is_valid_heif_ftyp(bytes) {
            return Ok((0, 0));
        }
        return Err("Invalid or truncated HEIC/HEIF header".to_string());
    }

    let dims: (u32, u32) = if mime == "image/png" || bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
            return Err("Invalid or truncated PNG header".to_string());
        }
        (parse_u32_be(&bytes[16..20]), parse_u32_be(&bytes[20..24]))
    } else if mime == "image/gif" || bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        if bytes.len() < 10 {
            return Err("Invalid or truncated GIF header".to_string());
        }
        (parse_u16_le(&bytes[6..8]) as u32, parse_u16_le(&bytes[8..10]) as u32)
    } else if mime == "image/webp" || (bytes.len() >= 16 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP") {
        if bytes.len() < 30 {
            return Err("Invalid or truncated WebP header".to_string());
        }
        match &bytes[12..16] {
            b"VP8X" => {
                let w = (u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0])) + 1;
                let h = (u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0])) + 1;
                (w, h)
            }
            b"VP8L" => {
                if bytes.len() < 25 || bytes[20] != 0x2F {
                    return Err("Invalid WebP VP8L header".to_string());
                }
                let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
                let w = (bits & 0x3FFF) + 1;
                let h = ((bits >> 14) & 0x3FFF) + 1;
                (w, h)
            }
            b"VP8 " => {
                if bytes.len() < 30 {
                    return Err("Invalid WebP VP8 header".to_string());
                }
                let w = (parse_u16_le(&bytes[26..28]) & 0x3FFF) as u32;
                let h = (parse_u16_le(&bytes[28..30]) & 0x3FFF) as u32;
                (w, h)
            }
            _ => return Err("Unsupported WebP chunk header".to_string()),
        }
    } else if mime == "image/jpeg" || bytes.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2usize;
        let mut found: Option<(u32, u32)> = None;
        while i + 3 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if marker == 0x00 || (0xD0..=0xD8).contains(&marker) || marker == 0x01 {
                continue;
            }
            if i + 1 >= bytes.len() {
                break;
            }
            let seg_len = parse_u16_be(&bytes[i..i + 2]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
            );
            if is_sof && seg_len >= 7 && i + 7 <= bytes.len() {
                let h = parse_u16_be(&bytes[i + 3..i + 5]) as u32;
                let w = parse_u16_be(&bytes[i + 5..i + 7]) as u32;
                found = Some((w, h));
                break;
            }
            i += seg_len;
        }
        found.ok_or_else(|| "Could not determine JPEG image dimensions".to_string())?
    } else {
        return Err("Unsupported image header".to_string());
    };

    if dims.0 == 0 || dims.1 == 0 || dims.0 > max_dim || dims.1 > max_dim {
        return Err(format!(
            "Image dimensions {}x{} exceed allowed limit (1..={})",
            dims.0, dims.1, max_dim
        ));
    }
    Ok(dims)
}

#[cfg(test)]
fn build_attachment_acp_block(
    att: &PromptAttachment,
    caps: &crate::acp_client::AgentCapabilitiesState,
) -> Option<serde_json::Value> {
    build_attachment_acp_block_checked(att, caps).ok().flatten()
}

/// Checks ISO BMFF (`video/mp4`, `video/quicktime`) containers for non-fragmented zero-duration tracks (`mvhd` duration == 0 without `mvex`).
pub fn check_mp4_mov_non_zero_duration(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("Video file is empty.".to_string());
    }
    let mut pos = 0usize;
    while pos + 8 <= bytes.len() {
        let raw_size = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let box_type = &bytes[pos + 4..pos + 8];
        let (box_size, header_len) = if raw_size == 1 {
            if pos + 16 > bytes.len() {
                break;
            }
            let ext = u64::from_be_bytes([
                bytes[pos + 8], bytes[pos + 9], bytes[pos + 10], bytes[pos + 11],
                bytes[pos + 12], bytes[pos + 13], bytes[pos + 14], bytes[pos + 15],
            ]) as usize;
            (ext, 16)
        } else if raw_size == 0 {
            (bytes.len() - pos, 8)
        } else {
            (raw_size, 8)
        };
        if box_size < header_len || pos + box_size > bytes.len() {
            break;
        }
        if box_type == b"moov" {
            let mut inner = pos + header_len;
            let moov_end = pos + box_size;
            let mut has_mvex = false;
            let mut mvhd_duration: Option<u64> = None;
            while inner + 8 <= moov_end {
                let c_size = u32::from_be_bytes([bytes[inner], bytes[inner + 1], bytes[inner + 2], bytes[inner + 3]]) as usize;
                let c_type = &bytes[inner + 4..inner + 8];
                if c_size < 8 || inner + c_size > moov_end {
                    break;
                }
                if c_type == b"mvex" {
                    has_mvex = true;
                } else if c_type == b"mvhd" && c_size >= 28 {
                    let version = bytes[inner + 8];
                    if version == 0 {
                        let dur = u32::from_be_bytes([
                            bytes[inner + 24], bytes[inner + 25], bytes[inner + 26], bytes[inner + 27],
                        ]) as u64;
                        mvhd_duration = Some(dur);
                    } else if version == 1 && c_size >= 40 {
                        let dur = u64::from_be_bytes([
                            bytes[inner + 32], bytes[inner + 33], bytes[inner + 34], bytes[inner + 35],
                            bytes[inner + 36], bytes[inner + 37], bytes[inner + 38], bytes[inner + 39],
                        ]);
                        mvhd_duration = Some(dur);
                    }
                }
                inner += c_size;
            }
            if !has_mvex && mvhd_duration == Some(0) {
                return Err("Video file has zero duration (empty MP4/MOV recording).".to_string());
            }
            return Ok(());
        }
        pos += box_size;
    }
    Ok(())
}

fn build_attachment_acp_block_checked(
    att: &PromptAttachment,
    caps: &crate::acp_client::AgentCapabilitiesState,
) -> Result<Option<serde_json::Value>, String> {
    let att_path = std::path::PathBuf::from(&att.path);
    let ext = att_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let explicit_mime = att
        .mime_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let inferred_image_mime = match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "heic" => Some("image/heic"),
        "heif" => Some("image/heif"),
        _ => None,
    };

    let inferred_audio_mime = match ext.as_str() {
        "mp3" => Some("audio/mpeg"),
        "wav" => Some("audio/wav"),
        "ogg" => Some("audio/ogg"),
        "m4a" => Some("audio/mp4"),
        "flac" => Some("audio/flac"),
        "aac" => Some("audio/aac"),
        "webm" => Some("audio/webm"),
        _ => None,
    };

    let inferred_video_mime = match ext.as_str() {
        "mp4" | "m4v" => Some("video/mp4"),
        "mov" => Some("video/quicktime"),
        "webm" => Some("video/webm"),
        "mkv" => Some("video/x-matroska"),
        "avi" => Some("video/x-msvideo"),
        _ => None,
    };

    let inferred_text_doc_mime = match ext.as_str() {
        "csv" => Some("text/csv"),
        "tsv" => Some("text/tab-separated-values"),
        "txt" => Some("text/plain"),
        "md" => Some("text/markdown"),
        "json" => Some("application/json"),
        "yaml" | "yml" => Some("application/yaml"),
        "xml" => Some("application/xml"),
        _ => None,
    };

    let inferred_binary_doc_mime = match ext.as_str() {
        "pdf" => Some("application/pdf"),
        "xlsx" => Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        "xls" => Some("application/vnd.ms-excel"),
        "docx" => Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        "pptx" => Some("application/vnd.openxmlformats-officedocument.presentationml.presentation"),
        "odt" => Some("application/vnd.oasis.opendocument.text"),
        "ods" => Some("application/vnd.oasis.opendocument.spreadsheet"),
        "odp" => Some("application/vnd.oasis.opendocument.presentation"),
        _ => None,
    };

    let mime = explicit_mime.unwrap_or_else(|| {
        inferred_image_mime
            .or(inferred_video_mime)
            .or(inferred_audio_mime)
            .or(inferred_binary_doc_mime)
            .or(inferred_text_doc_mime)
            .unwrap_or("")
            .to_string()
    });

    build_attachment_acp_block_with_mime(
        &att_path,
        &mime,
        inferred_text_doc_mime.is_some(),
        inferred_binary_doc_mime.is_some(),
        caps,
    )
}

fn build_attachment_acp_block_with_mime(
    att_path: &std::path::Path,
    mime: &str,
    is_text_doc: bool,
    is_binary_doc: bool,
    caps: &crate::acp_client::AgentCapabilitiesState,
) -> Result<Option<serde_json::Value>, String> {
    if mime.starts_with("image/") {
        if !caps.supports_image {
            return Ok(None);
        }
        let bytes = std::fs::read(att_path).map_err(|e| format!("Failed to read image {:?}: {}", att_path.file_name().unwrap_or_default(), e))?;
        if bytes.is_empty() {
            return Err("Attached image file is empty.".to_string());
        }
        if bytes.len() > 10 * 1024 * 1024 {
            return Err("Attached image exceeds the 10 MiB inline attachment limit.".to_string());
        }
        check_image_dimensions_within_limit(&bytes, mime, 32_768)?;
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
        return Ok(Some(serde_json::json!({
            "type": "image",
            "data": encoded,
            "mimeType": mime,
        })));
    }

    if mime.starts_with("audio/") {
        if !caps.supports_audio {
            return Ok(None);
        }
        let bytes = std::fs::read(att_path).map_err(|e| format!("Failed to read audio {:?}: {}", att_path.file_name().unwrap_or_default(), e))?;
        if bytes.is_empty() {
            return Err("Attached audio file is empty.".to_string());
        }
        if bytes.len() > 10 * 1024 * 1024 {
            return Err("Attached audio exceeds the 10 MiB inline attachment limit.".to_string());
        }
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
        return Ok(Some(serde_json::json!({
            "type": "audio",
            "data": encoded,
            "mimeType": mime,
        })));
    }

    let build_file_uri = || -> String {
        let uri_norm = att_path.to_string_lossy().replace('\\', "/");
        if uri_norm.starts_with('/') {
            format!("file://{}", uri_norm)
        } else {
            format!("file:///{}", uri_norm)
        }
    };

    if mime.starts_with("video/") {
        if !caps.supports_embedded_context {
            return Ok(None);
        }
        let meta = std::fs::metadata(att_path)
            .map_err(|e| format!("Failed to read video {:?}: {}", att_path.file_name().unwrap_or_default(), e))?;
        if meta.len() == 0 {
            return Err("Attached video file is empty.".to_string());
        }
        // Large videos (>8 MiB) fall back to their @path reference so the agent inspects them on disk.
        if meta.len() > 8 * 1024 * 1024 {
            return Ok(None);
        }
        let bytes = std::fs::read(att_path).map_err(|e| format!("Failed to read video {:?}: {}", att_path.file_name().unwrap_or_default(), e))?;
        if bytes.is_empty() {
            return Err("Attached video file is empty.".to_string());
        }
        if matches!(mime, "video/mp4" | "video/quicktime") {
            check_mp4_mov_non_zero_duration(&bytes)?;
        }
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
        return Ok(Some(serde_json::json!({
            "type": "resource",
            "resource": {
                "uri": build_file_uri(),
                "mimeType": mime,
                "blob": encoded,
            }
        })));
    }

    if caps.supports_embedded_context && (is_text_doc || is_binary_doc) {
        let uri = build_file_uri();
        if is_text_doc {
            let meta = match std::fs::metadata(att_path) {
                Ok(m) => m,
                Err(_) => return Ok(None),
            };
            // Large text files (>512 KiB) fall back cleanly to @path reference in the prompt text.
            if meta.len() > 512 * 1024 {
                return Ok(None);
            }
            let text = std::fs::read_to_string(att_path).map_err(|e| format!("Failed to read text document: {}", e))?;
            return Ok(Some(serde_json::json!({
                "type": "resource",
                "resource": {
                    "uri": uri,
                    "mimeType": mime,
                    "text": text,
                }
            })));
        } else {
            let meta = match std::fs::metadata(att_path) {
                Ok(m) => m,
                Err(_) => return Ok(None),
            };
            if meta.len() == 0 {
                return Err("Attached document is empty.".to_string());
            }
            // Large binary documents (>8 MiB) fall back cleanly to @path reference in the prompt text.
            if meta.len() > 8 * 1024 * 1024 {
                return Ok(None);
            }
            let bytes = std::fs::read(att_path).map_err(|e| format!("Failed to read document {:?}: {}", att_path.file_name().unwrap_or_default(), e))?;
            if bytes.is_empty() {
                return Err("Attached document is empty.".to_string());
            }
            let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
            return Ok(Some(serde_json::json!({
                "type": "resource",
                "resource": {
                    "uri": uri,
                    "mimeType": mime,
                    "blob": encoded,
                }
            })));
        }
    }

    Ok(None)
}

/// Builds ACP `session/prompt` content blocks, omitting an empty leading `text`
/// block when media/resource attachments are supplied without accompanying prose.
pub fn build_acp_prompt_blocks(
    final_prompt: &str,
    attachment_blocks: Vec<serde_json::Value>,
) -> Vec<serde_json::Value> {
    let mut prompt_blocks = Vec::with_capacity(attachment_blocks.len() + 1);
    if !final_prompt.trim().is_empty() || attachment_blocks.is_empty() {
        prompt_blocks.push(serde_json::json!({
            "type": "text",
            "text": final_prompt
        }));
    }
    prompt_blocks.extend(attachment_blocks);
    prompt_blocks
}

/// Builds a compact, bounded prior-turn context recap when ACP `session/resume` fails
/// (e.g. `-32002` resource not found) and execution falls back to `session/new`.
pub fn build_resume_fallback_context_prefix(
    messages: &[Message],
    exclude_message_id: &str,
    max_chars: usize,
) -> Option<String> {
    if max_chars == 0 {
        return None;
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut used_chars = 0usize;

    for msg in messages.iter().rev() {
        if msg.id == exclude_message_id {
            continue;
        }
        let trimmed = msg.content.trim();
        if trimmed.is_empty() {
            continue;
        }

        let role_label = if msg.role == "user" {
            "User"
        } else if msg.role == "assistant" {
            "Assistant"
        } else {
            "System"
        };

        let mut snippet = trimmed.to_string();
        if snippet.len() > 1200 {
            let mut end = 1200;
            while end > 0 && !snippet.is_char_boundary(end) {
                end -= 1;
            }
            snippet.truncate(end);
            snippet.push_str("...");
        }

        let formatted = format!("[{}]: {}", role_label, snippet);
        let added_len = formatted.len() + if chunks.is_empty() { 0 } else { 2 };
        if !chunks.is_empty() && used_chars + added_len > max_chars {
            break;
        }
        used_chars += added_len;
        chunks.push(formatted);
    }

    if chunks.is_empty() {
        return None;
    }

    chunks.reverse();
    Some(format!(
        "[Recovered Prior Conversation Context — original CLI session could not be resumed]\n{}\n\n---\n[Current User Request]\n",
        chunks.join("\n\n")
    ))
}

#[tauri::command]
pub fn get_acp_runtime_info(
    state: State<AppState>,
) -> crate::acp_client::AgentCapabilitiesState {
    state.acp_session.get_agent_capabilities()
}

#[tauri::command]
pub async fn send_prompt(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    workspace_id: String,
    prompt: String,
    model: String,
    approval_mode: Option<String>,
    message_id: Option<String>,
    attachments: Option<Vec<PromptAttachment>>,
) -> Result<u64, String> {
    let now = Utc::now().to_rfc3339();

    let final_msg_id = message_id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| format!("msg-{}", Uuid::new_v4()));

    // 1. Save user prompt to local database
    let user_msg = Message {
        id: final_msg_id.clone(),
        session_id: session_id.clone(),
        role: "user".to_string(),
        content: prompt.clone(),
        tool_calls_json: None,
        token_count: 0,
        acp_message_id: None,
        created_at: now.clone(),
    };
    state.db.save_message(user_msg)?;

    // 2. Determine workspace path and engine options
    let ws = state.db.get_workspace(&workspace_id)?;
    let ws_path = ws.as_ref().map(|w| PathBuf::from(&w.path));
    let reasoning_effort = ws.as_ref().and_then(|w| w.reasoning_effort.clone());
    let sandbox_enabled = ws.as_ref().and_then(|w| w.sandbox_enabled).unwrap_or(false);
    let agent_name = ws.as_ref().and_then(|w| w.agent_name.clone());
    let additional_dirs = ws.as_ref().and_then(|w| w.additional_dirs.clone());
    let system_prompt_text = ws
        .as_ref()
        .and_then(|w| w.system_prompt.clone())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // Resolve active CLI engine (global app-level setting, defaults to "gemini" if not persisted by user)
    let active_engine = state.db.get_setting("active_cli_engine")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());

    let adapter = crate::engines::get_adapter(&active_engine);
    let engine_desc = adapter.static_descriptor();
    let sanitized_model = adapter.sanitize_model(&model);

    // Resolve effective approval mode and composite process key
    let effective_mode = adapter.normalize_approval_mode(approval_mode.as_deref().unwrap_or("default"));
    state.acp_session.set_session_mode(&session_id, effective_mode);

    let effort_key = if engine_desc.capabilities.supports_reasoning_effort {
        reasoning_effort.as_deref().unwrap_or("")
    } else {
        ""
    };
    let agent_key = if engine_desc.capabilities.supports_agent_persona {
        agent_name.as_deref().unwrap_or("")
    } else {
        ""
    };
    let dirs_key = additional_dirs.as_deref().unwrap_or("");
    let process_key = format!(
        "{}::{}::{}::{}::{}::{}::{}",
        workspace_id, adapter.id(), effective_mode, effort_key, sandbox_enabled, agent_key, dirs_key
    );

    // 3. Ensure CLI process is spawned and ACP connected
    let mut ws_guard = state.active_process_workspace.lock().await;
    let needs_spawn = match &*ws_guard {
        Some(current_key) => current_key != &process_key,
        None => true,
    };

    if needs_spawn {
        // 1. Terminate previous CLI process tree if still alive
        {
            let mut child_guard = state.active_child.lock().await;
            if let Some(old_child) = child_guard.take() {
                crate::process_manager::ProcessSupervisor::terminate_child(old_child);
            }
        }

        state.acp_session.clear_sessions();

        let cli_bin = match adapter.find_executable() {
            Some(p) => p,
            None => {
                let assistant_id = format!("msg-{}", Uuid::new_v4());
                let fallback_text = format!(
                    "**[Offline / Mock Mode]**\n\n{} could not be located on your system PATH or standard installation directories.\n\nPrompt received:\n> {}\n\nInstall hint: `{}` or switch active CLI engines in Settings.",
                    engine_desc.display_name, prompt, engine_desc.install_hint
                );
                let assistant_msg = Message {
                    id: assistant_id,
                    session_id: session_id.clone(),
                    role: "assistant".to_string(),
                    content: fallback_text.clone(),
                    tool_calls_json: None,
                    token_count: 50,
                    acp_message_id: None,
                    created_at: Utc::now().to_rfc3339(),
                };
                let _ = state.db.save_message(assistant_msg);

                let _ = app.emit("acp-chunk", StreamChunkPayload {
                    session_id: session_id.clone(),
                    delta: fallback_text,
                    is_done: true,
                });
                return Ok(0);
            }
        };

        let extra_args = adapter.build_acp_args(
            &sanitized_model,
            effective_mode,
            reasoning_effort.as_deref(),
            agent_name.as_deref(),
            sandbox_enabled,
            additional_dirs.as_deref(),
        );

        let auth_mode = state.db.get_setting("gemini_auth_mode")
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                if let Ok(Some(key)) = state.db.get_setting("gemini_api_key") {
                    if !key.trim().is_empty() {
                        return "api_key".to_string();
                    }
                }
                "vertex_ai".to_string()
            });

        let mut global_envs = Vec::new();
        if auth_mode == "vertex_ai" {
            global_envs.push(("GOOGLE_GENAI_USE_VERTEXAI".to_string(), "true".to_string()));
            let db_proj = state.db.get_setting("google_cloud_project").ok().flatten();
            if let Some(proj) = crate::commands::setup::resolve_effective_google_cloud_project(db_proj.as_deref()) {
                global_envs.push(("GOOGLE_CLOUD_PROJECT".to_string(), proj));
            }
            if let Ok(Some(loc)) = state.db.get_setting("google_cloud_location") {
                if !loc.trim().is_empty() {
                    let valid_loc = crate::commands::setup::validate_vertex_location(&loc)?;
                    global_envs.push(("GOOGLE_CLOUD_LOCATION".to_string(), valid_loc));
                }
            }
            if let Ok(Some(creds)) = state.db.get_setting("google_app_credentials") {
                if !creds.trim().is_empty() {
                    global_envs.push(("GOOGLE_APPLICATION_CREDENTIALS".to_string(), creds.trim().to_string()));
                }
            }
        } else {
            if let Ok(Some(key)) = state.db.get_setting("gemini_api_key") {
                if !key.trim().is_empty() {
                    global_envs.push(("GEMINI_API_KEY".to_string(), key.trim().to_string()));
                }
            }
        }

        adapter.append_db_engine_envs(&state.db, &mut global_envs);

        match state.supervisor.spawn_agent(&active_engine, &cli_bin, ws_path.clone(), &extra_args, &global_envs) {
            Ok(mut child) => {
                if let Some(stdin) = child.stdin.take() {
                    state.acp_session.set_stdin(Box::new(stdin)).await;
                }

                if let Some(stdout) = child.stdout.take() {
                    let app_clone = app.clone();
                    let session_clone = session_id.clone();
                    let acp_clone = state.acp_session.clone();
                    let active_ws_clone = state.active_process_workspace.clone();
                    let active_child_clone = state.active_child.clone();
                    let child_pid = child.id();
                    std::thread::spawn(move || {
                        let reader = BufReader::new(stdout);
                        for line in reader.lines() {
                            if let Ok(l) = line {
                                handle_acp_line(&l, &app_clone, &acp_clone, &session_clone);
                            }
                        }
                        // When stdout closes (CLI process crashed, exited, or pipe broken):
                        // Enforce global lock order (`active_process_workspace` -> `active_child`) and never
                        // hold `active_child` across another lock acquisition.
                        tauri::async_runtime::spawn(async move {
                            let taken_child = {
                                let mut child_lock = active_child_clone.lock().await;
                                match child_lock.as_ref() {
                                    Some(c) if c.id() == child_pid => child_lock.take(),
                                    _ => None,
                                }
                            };

                            if let Some(c) = taken_child {
                                crate::process_manager::ProcessSupervisor::terminate_child(c);
                                acp_clone.fail_all_pending_requests("CLI process exited unexpectedly");

                                let mut ws_lock = active_ws_clone.lock().await;
                                let child_lock = active_child_clone.lock().await;
                                if child_lock.is_none() && ws_lock.is_some() {
                                    *ws_lock = None;
                                    drop(child_lock);
                                    drop(ws_lock);

                                    let _ = app_clone.emit("acp-chunk", StreamChunkPayload {
                                        session_id: session_clone,
                                        delta: String::new(),
                                        is_done: true,
                                    });
                                }
                            }
                        });
                    });
                }

                if let Some(stderr) = child.stderr.take() {
                    let app_clone = app.clone();
                    std::thread::spawn(move || {
                        let reader = BufReader::new(stderr);
                        for line in reader.lines() {
                            if let Ok(l) = line {
                                let _ = app_clone.emit("acp-stderr", l);
                            }
                        }
                    });
                }

                {
                    let mut child_guard = state.active_child.lock().await;
                    *child_guard = Some(child);
                }

                // Send initialize request while still holding ws_guard so concurrent send_prompt calls
                // never bypass initialization or observe uninitialized capabilities.
                match state.acp_session.send_request_with_response("initialize", serde_json::json!({
                    "protocolVersion": 1,
                    "clientCapabilities": {
                        "terminal": true
                    },
                    "clientInfo": {
                        "name": "GeminiDesktop",
                        "version": env!("CARGO_PKG_VERSION"),
                        "engine": active_engine
                    }
                })).await {
                    Ok(init_res) => {
                        let caps = state.acp_session.set_agent_capabilities_from_init(&init_res);
                        *ws_guard = Some(process_key);
                        drop(ws_guard);
                        let _ = app.emit("acp-capabilities-updated", serde_json::json!({
                            "engine": active_engine,
                            "capabilities": caps,
                        }));
                    }
                    Err(init_err) => {
                        {
                            let mut child_guard = state.active_child.lock().await;
                            if let Some(failed_child) = child_guard.take() {
                                crate::process_manager::ProcessSupervisor::terminate_child(failed_child);
                            }
                        }
                        *ws_guard = None;
                        state.acp_session.clear_sessions();
                        drop(ws_guard);
                        return Err(format!("Failed to initialize {} CLI ACP session: {}", active_engine, init_err));
                    }
                }
            }
            Err(e) => {
                let assistant_id = format!("msg-{}", Uuid::new_v4());
                let fallback_text = format!(
                    "**[Offline / Mock Mode]**\n\nFailed to launch {} CLI at `{}` (`{}`).\n\nPrompt received:\n> {}\n\nPlease check permissions or verify your CLI installation.",
                    engine_desc.short_name, cli_bin.display(), e, prompt
                );
                let assistant_msg = Message {
                    id: assistant_id,
                    session_id: session_id.clone(),
                    role: "assistant".to_string(),
                    content: fallback_text.clone(),
                    tool_calls_json: None,
                    token_count: 50,
                    acp_message_id: None,
                    created_at: Utc::now().to_rfc3339(),
                };
                let _ = state.db.save_message(assistant_msg);

                let _ = app.emit("acp-chunk", StreamChunkPayload {
                    session_id: session_id.clone(),
                    delta: fallback_text,
                    is_done: true,
                });
                return Ok(0);
            }
        }
    } else {
        drop(ws_guard);
    }

    let ws_path_str = ws.as_ref().map(|w| w.path.clone()).unwrap_or_else(|| ".".to_string());
    state.acp_session.set_workspace_dir(std::path::PathBuf::from(&ws_path_str));
    let should_track = ws.as_ref().and_then(|w| w.track_file_changes).unwrap_or(false);
    state.acp_session.set_track_file_changes(should_track);

    let caps = state.acp_session.get_agent_capabilities();
    let mut acp_session_res_val: Option<serde_json::Value> = None;

    // 4. Establish session context & send prompt over ACP (preferring session/resume when supported)
    let mcp_bundle = crate::commands::mcp::get_active_mcp_bundle_for_session(
        ws.as_ref().map(|w| w.path.as_str()),
        &active_engine,
    );
    let session_create_ctx = AcpSessionCreateCtx {
        active_engine: &active_engine,
        ws_path_str: &ws_path_str,
        active_mcp_servers: &mcp_bundle.servers,
        eager_mcp_servers: &mcp_bundle.eager_server_names,
        supports_additional_dirs: caps.supports_additional_dirs,
        additional_dirs: additional_dirs.as_deref(),
        supports_system_prompt_append: engine_desc.capabilities.supports_system_prompt_append
            && caps.supports_system_prompt_append,
        system_prompt_text: system_prompt_text.as_deref(),
    };

    let (mut acp_session_id, mut resume_fallback_context) = match state.acp_session.get_acp_session_id(&session_id) {
        Some(id) => (id, None),
        None => {
            let mut resumed_id: Option<String> = None;
            let mut resume_failed_reason: Option<String> = None;
            if caps.supports_resume {
                if let Ok(Some(db_session)) = state.db.get_session(&session_id) {
                    if let (Some(saved_acp_id), Some(saved_engine)) = (db_session.acp_session_id, db_session.acp_engine) {
                        if !saved_acp_id.trim().is_empty() && saved_engine == active_engine {
                            let mut resume_map = serde_json::Map::new();
                            resume_map.insert("sessionId".to_string(), serde_json::json!(saved_acp_id));
                            resume_map.insert("cwd".to_string(), serde_json::json!(ws_path_str));
                            resume_map.insert("mcpServers".to_string(), serde_json::Value::Array(mcp_bundle.servers.clone()));
                            if active_engine.eq_ignore_ascii_case("agy") {
                                if let Some(meta_val) = crate::commands::mcp::build_agy_acp_session_meta(None, &mcp_bundle.eager_server_names) {
                                    resume_map.insert("_meta".to_string(), meta_val);
                                }
                            }
                            let resume_params = serde_json::Value::Object(resume_map);
                            match state.acp_session.send_request_with_response("session/resume", resume_params).await {
                                Ok(res) => {
                                    let sid = res.get("sessionId")
                                        .and_then(|s| s.as_str())
                                        .unwrap_or(&saved_acp_id)
                                        .to_string();
                                    state.acp_session.register_session_mapping(&session_id, &sid);
                                    acp_session_res_val = Some(res);
                                    resumed_id = Some(sid);
                                }
                                Err(err_msg) => {
                                    resume_failed_reason = Some(err_msg);
                                }
                            }
                        }
                    }
                }
            }

            if let Some(id) = resumed_id {
                (id, None)
            } else {
                let (assigned_id, res) = create_new_acp_session(&state, &session_id, &session_create_ctx).await?;
                acp_session_res_val = Some(res);

                let fallback_prefix = if let Some(reason) = resume_failed_reason {
                    let seed = state
                        .db
                        .list_messages(&session_id)
                        .ok()
                        .and_then(|msgs| build_resume_fallback_context_prefix(&msgs, &final_msg_id, 6000));
                    let seeded = seed.is_some();
                    let is_32002 = reason.contains("-32002");
                    let notice_msg = match (seeded, is_32002) {
                        (true, true) => "Previous CLI trajectory could not be resumed (-32002). Started a fresh CLI session seeded with prior conversation history.".to_string(),
                        (true, false) => "Previous CLI session could not be resumed. Started a fresh CLI session seeded with prior conversation history.".to_string(),
                        (false, true) => "Previous CLI trajectory was not found (-32002). Started a fresh CLI session.".to_string(),
                        (false, false) => "Previous CLI session could not be resumed. Started a fresh CLI session.".to_string(),
                    };
                    let _ = app.emit("acp-session-reset", serde_json::json!({
                        "sessionId": session_id,
                        "reason": reason,
                        "seededHistory": seeded,
                        "message": notice_msg,
                    }));
                    seed
                } else {
                    None
                };

                (assigned_id, fallback_prefix)
            }
        }
    };

    // Apply model & mode, recovering cleanly if upstream reports -32002 (stale session)
    let acp_mode_opt: Option<&str> = adapter.map_acp_mode(effective_mode);
    if let Err(stale_reason) = apply_session_model_and_mode(
        &state.acp_session,
        &acp_session_id,
        &sanitized_model,
        acp_mode_opt,
    )
    .await
    {
        state.acp_session.remove_session(&session_id);
        let _ = state.db.update_session_acp_binding(&session_id, None, None);

        let (recovered_id, res) = create_new_acp_session(&state, &session_id, &session_create_ctx).await?;
        acp_session_res_val = Some(res);
        acp_session_id = recovered_id;

        if resume_fallback_context.is_none() {
            resume_fallback_context = state
                .db
                .list_messages(&session_id)
                .ok()
                .and_then(|msgs| build_resume_fallback_context_prefix(&msgs, &final_msg_id, 6000));
        }
        let _ = app.emit("acp-session-reset", serde_json::json!({
            "sessionId": session_id,
            "reason": stale_reason,
            "seededHistory": resume_fallback_context.is_some(),
            "message": "Active CLI trajectory expired (-32002). Recreated a fresh CLI session with prior context.",
        }));

        let _ = apply_session_model_and_mode(
            &state.acp_session,
            &acp_session_id,
            &sanitized_model,
            acp_mode_opt,
        )
        .await;
    }

    if let Some(ref session_meta) = acp_session_res_val {
        if session_meta.get("models").is_some() || session_meta.get("modes").is_some() {
            let _ = app.emit("acp-session-capabilities", serde_json::json!({
                "sessionId": session_id,
                "models": session_meta.get("models"),
                "modes": session_meta.get("modes"),
            }));
        }
    }

    state.acp_session.set_active_local_session(&session_id);

    let base_prompt = resolve_git_context(&prompt, ws_path.as_deref());
    let final_prompt = if let Some(prefix) = resume_fallback_context {
        format!("{}{}", prefix, base_prompt)
    } else {
        base_prompt
    };
    let mut attachment_blocks = Vec::new();
    if let Some(att_list) = attachments.as_ref() {
        for att in att_list {
            if let Some(block) = build_attachment_acp_block_checked(att, &caps)? {
                attachment_blocks.push(block);
            }
        }
    }
    let prompt_blocks = build_acp_prompt_blocks(&final_prompt, attachment_blocks);

    let prompt_params = serde_json::json!({
        "sessionId": acp_session_id,
        "prompt": prompt_blocks
    });

    let req_id = state.acp_session.send_prompt_request(&session_id, prompt_params).await?;
    Ok(req_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewindResult {
    pub rewound_messages_count: usize,
    pub restored_files: Vec<String>,
    pub previous_prompt: Option<String>,
}

pub const USER_STEERING_INSTRUCTION: &str = "Internal instruction: Re-evaluate the active plan using this user steering update. Classify it as ADD_TASK, MODIFY_TASK, CANCEL_TASK, or EXTRA_CONTEXT. Apply minimal-diff changes only to affected tasks and keep unaffected tasks active. Do not cancel/skip tasks unless the user explicitly cancels them. Acknowledge the steering briefly and state the course correction.";

pub fn build_user_steering_prompt(hint: &str, is_plan_mode: bool) -> String {
    if is_plan_mode {
        format!(
            "User steering update:\n{}\n\n{}",
            hint.trim(),
            USER_STEERING_INSTRUCTION
        )
    } else {
        format!(
            "User steering update:\n{}\n\nPlease adapt your execution according to this user guidance.",
            hint.trim()
        )
    }
}

#[tauri::command]
pub async fn steer_prompt(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    hint: String,
) -> Result<(), String> {
    let trimmed = hint.trim();
    if trimmed.is_empty() {
        return Err("Steering hint cannot be empty".to_string());
    }

    let active_engine = state.db.get_setting("active_cli_engine")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());
    let adapter_caps = crate::engines::get_adapter(&active_engine).static_descriptor().capabilities;

    let current_mode = state.acp_session.get_session_mode(&session_id);
    let is_plan_mode = current_mode == "plan";

    // For engines without concurrent steering support (e.g. Gemini CLI), cancel in-flight generation first.
    if !adapter_caps.supports_concurrent_steer && state.acp_session.has_pending_prompt_for_session(&session_id) {
        let _ = state.acp_session.send_cancel(Some(&session_id), None).await;
        // Delay to allow cancellation to propagate through ACP
        tokio::time::sleep(tokio::time::Duration::from_millis(250)).await;
    }

    // 2. Format steering prompt instruction (adapting for plan mode vs general mode)
    let steering_prompt = build_user_steering_prompt(trimmed, is_plan_mode);

    // 3. Obtain current ACP session ID
    let acp_sid = match state.acp_session.get_acp_session_id(&session_id) {
        Some(id) => id,
        None => {
            let _ = app.emit("acp-chunk", StreamChunkPayload {
                session_id: session_id.clone(),
                delta: format!("\n\n> 🎯 **[Offline Mock Steer]** Received steering hint: *{}*\n", trimmed),
                is_done: true,
            });
            return Ok(());
        }
    };

    state.acp_session.set_active_local_session(&session_id);

    let prompt_params = serde_json::json!({
        "sessionId": acp_sid,
        "prompt": [
            {
                "type": "text",
                "text": steering_prompt
            }
        ]
    });

    // 4. Send steering prompt to the model in the same active ACP session
    let _ = state.acp_session.send_prompt_request(&session_id, prompt_params).await?;

    let _ = app.emit("acp-steer", serde_json::json!({
        "session_id": session_id,
        "hint": trimmed,
        "timestamp": Utc::now().to_rfc3339(),
    }));

    Ok(())
}

fn add_cleaned_rel_path(files: &mut Vec<String>, raw: &str, ws_path: &std::path::Path) {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`');
    if trimmed.is_empty() || trimmed.contains("..") {
        return;
    }
    let p = std::path::Path::new(trimmed);
    let norm = if p.is_absolute() {
        if let Ok(rel) = p.strip_prefix(ws_path) {
            rel.to_string_lossy().replace('\\', "/")
        } else {
            return;
        }
    } else {
        trimmed.replace('\\', "/")
    };

    let norm_clean = norm.trim_start_matches("./").to_string();
    if !norm_clean.is_empty() && !norm_clean.starts_with(".git") && !norm_clean.starts_with("node_modules") {
        if !files.contains(&norm_clean) {
            files.push(norm_clean);
        }
    }
}

fn extract_potential_filenames(files: &mut Vec<String>, text: &str, ws_path: &std::path::Path) {
    for word in text.split_whitespace() {
        let clean = word.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '.' && c != '_' && c != '-' && c != '/' && c != '\\');
        if clean.contains('.') && !clean.ends_with('.') && !clean.starts_with('.') && !clean.contains("http") && !clean.contains("www.") {
            let candidate_path = ws_path.join(clean);
            if candidate_path.exists() {
                add_cleaned_rel_path(files, clean, ws_path);
            }
        }
    }
}

pub fn extract_files_from_messages(messages: &[Message], ws_path: &std::path::Path) -> Vec<String> {
    let mut files = Vec::new();

    for m in messages {
        if let Some(ref json_str) = m.tool_calls_json {
            if let Ok(serde_json::Value::Array(tool_list)) = serde_json::from_str::<serde_json::Value>(json_str) {
                for tool in tool_list {
                    if let Some(params) = tool.get("parameters") {
                        if let Some(obj) = params.as_object() {
                            for key in &["filePath", "file_path", "path", "target_path", "targetPath", "file", "filename", "destination"] {
                                if let Some(val) = obj.get(*key).and_then(|v| v.as_str()) {
                                    add_cleaned_rel_path(&mut files, val, ws_path);
                                }
                            }
                        }
                    }
                    if let Some(title) = tool.get("title").and_then(|t| t.as_str()) {
                        extract_potential_filenames(&mut files, title, ws_path);
                    }
                    if let Some(summary) = tool.get("summary").and_then(|s| s.as_str()) {
                        extract_potential_filenames(&mut files, summary, ws_path);
                    }
                }
            }
        }

        extract_potential_filenames(&mut files, &m.content, ws_path);
    }

    files.sort();
    files.dedup();
    files
}

fn is_safe_workspace_rel_path(rel_path: &str) -> bool {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let p = std::path::Path::new(trimmed);
    !p.is_absolute()
        && p.components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// Collects candidate workspace/repo-relative paths to restore during `rewind_turn` using
/// mutating tool-call records and `git status --porcelain` entries modified within the turn window.
pub fn collect_rewind_target_files(
    ws_path: &std::path::Path,
    repo_root: &std::path::Path,
    target_messages: &[Message],
    porcelain_status_output: Option<&str>,
) -> Vec<String> {
    let mut target_files: Vec<String> = Vec::new();

    for ws_rel in crate::commands::session_diff::extract_files_from_session_messages(target_messages, ws_path) {
        if !is_safe_workspace_rel_path(&ws_rel) {
            continue;
        }
        let abs = ws_path.join(&ws_rel);
        if let Ok(repo_rel) = abs.strip_prefix(repo_root) {
            let norm = repo_rel.to_string_lossy().replace('\\', "/");
            if is_safe_workspace_rel_path(&norm) && !target_files.contains(&norm) {
                target_files.push(norm);
            }
        } else if !target_files.contains(&ws_rel) {
            target_files.push(ws_rel);
        }
    }

    let earliest_ts = target_messages
        .iter()
        .filter_map(|m| chrono::DateTime::parse_from_rfc3339(&m.created_at).ok())
        .min()
        .map(|dt| dt.with_timezone(&Utc));

    if let (Some(status_text), Some(turn_time)) = (porcelain_status_output, earliest_ts) {
        let (staged, unstaged) = crate::commands::git::parse_porcelain_v1(status_text);
        for item in staged.into_iter().chain(unstaged) {
            if !is_safe_workspace_rel_path(&item.path) {
                continue;
            }
            let full_path = repo_root.join(&item.path);
            let was_modified_in_turn = full_path
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .map(|mod_time| {
                    let mod_dt: chrono::DateTime<Utc> = mod_time.into();
                    mod_dt >= turn_time - chrono::Duration::seconds(15)
                })
                .unwrap_or(false);

            if was_modified_in_turn && !target_files.contains(&item.path) {
                target_files.push(item.path);
            }
        }
    }

    target_files.sort();
    target_files.dedup();
    target_files
}

fn revert_turn_code_changes_sync(
    ws_path: &std::path::Path,
    target_messages: &[Message],
) -> Vec<String> {
    let mut restored_files = Vec::new();
    if !ws_path.exists() {
        return restored_files;
    }

    let repo_root = crate::commands::git::resolve_git_workdir(ws_path);
    let status_text = crate::commands::git::run_git_command(
        &repo_root,
        &["-c", "core.quotepath=false", "status", "--porcelain", "-uall"],
    )
    .ok()
    .filter(|o| o.status.success())
    .or_else(|| {
        crate::commands::git::run_git_command(&repo_root, &["status", "--porcelain", "-uall"])
            .ok()
            .filter(|o| o.status.success())
    })
    .map(|o| String::from_utf8_lossy(&o.stdout).to_string());

    let target_files = collect_rewind_target_files(
        ws_path,
        &repo_root,
        target_messages,
        status_text.as_deref(),
    );

    // Selectively revert or remove ONLY the files identified for this turn.
    // Never run blind git clean -fd across the workspace to avoid wiping earlier untracked files.
    for file_rel in target_files {
        if !is_safe_workspace_rel_path(&file_rel) {
            continue;
        }
        let full_path = repo_root.join(&file_rel);

        let is_tracked = crate::commands::git::is_file_tracked_by_git(&repo_root, &file_rel)
            || crate::commands::git::is_file_in_git_head(&repo_root, &file_rel);

        if is_tracked {
            let _ = crate::commands::git::run_git_command(
                &repo_root,
                &["restore", "--staged", "--", &file_rel],
            );
            let restore_ok = crate::commands::git::run_git_command(
                &repo_root,
                &["restore", "--", &file_rel],
            )
            .map(|o| o.status.success())
            .unwrap_or(false);
            let restored = if restore_ok {
                true
            } else {
                crate::commands::git::run_git_command(
                    &repo_root,
                    &["checkout", "HEAD", "--", &file_rel],
                )
                .map(|o| o.status.success())
                .unwrap_or(false)
            };
            if restored {
                restored_files.push(file_rel);
            }
        } else if full_path.exists() {
            if full_path.is_file() {
                if std::fs::remove_file(&full_path).is_ok() {
                    restored_files.push(file_rel);
                }
            } else if full_path.is_dir() && std::fs::remove_dir_all(&full_path).is_ok() {
                restored_files.push(file_rel);
            }
        }
    }

    restored_files
}

#[tauri::command]
pub async fn rewind_turn(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    workspace_id: String,
    target_message_id: String,
    revert_code: bool,
    revert_messages: Option<bool>,
) -> Result<RewindResult, String> {
    // 1. Cancel active turn for this session if running
    let _ = state.acp_session.send_cancel(Some(&session_id), None).await;

    // 2. Clear ACP session mapping (close upstream session if supported + memory + DB binding)
    state.acp_session.close_session_if_supported(&session_id).await;
    let _ = state.db.update_session_acp_binding(&session_id, None, None);

    // 3. Delete or inspect messages from database
    let should_revert_messages = revert_messages.unwrap_or(true);
    let (count, prev_prompt, target_messages) = if should_revert_messages {
        state.db.delete_messages_from(&session_id, &target_message_id)?
    } else {
        state.db.get_messages_from(&session_id, &target_message_id)?
    };

    // 4. Optionally selectively revert code modifications
    let mut restored_files = Vec::new();
    if revert_code {
        if let Some(ws) = state.db.get_workspace(&workspace_id)? {
            let ws_path = std::path::PathBuf::from(&ws.path);
            let target_messages_for_revert = target_messages;
            restored_files = tokio::task::spawn_blocking(move || {
                revert_turn_code_changes_sync(&ws_path, &target_messages_for_revert)
            })
            .await
            .map_err(|e| format!("Rewind code task failed: {}", e))?;
        }
    }

    // 5. Emit acp-rewind event
    let _ = app.emit("acp-rewind", serde_json::json!({
        "session_id": session_id,
        "rewound_count": count,
        "restored_files": restored_files,
    }));

    Ok(RewindResult {
        rewound_messages_count: count,
        restored_files,
        previous_prompt: prev_prompt,
    })
}

#[tauri::command]
pub async fn cancel_prompt(
    state: State<'_, AppState>,
    request_id: Option<u64>,
    session_id: Option<String>,
) -> Result<(), String> {
    state.acp_session.send_cancel(session_id.as_deref(), request_id).await
}

#[tauri::command]
pub async fn respond_tool_permission(
    state: State<'_, AppState>,
    request_id: serde_json::Value,
    option_id: Option<String>,
    allowed: Option<bool>,
    answer: Option<String>,
) -> Result<(), String> {
    state
        .acp_session
        .respond_permission_with_answer(request_id, option_id, allowed.unwrap_or(true), answer)
        .await
}

#[tauri::command]
pub async fn restart_gemini_session(state: State<'_, AppState>) -> Result<String, String> {
    let mut ws_guard = state.active_process_workspace.lock().await;
    let mut child_guard = state.active_child.lock().await;
    if let Some(old_child) = child_guard.take() {
        crate::process_manager::ProcessSupervisor::terminate_child(old_child);
    }
    *ws_guard = None;
    state.acp_session.clear_sessions();
    Ok("Gemini CLI session reset successfully. Next prompt will launch with updated environment.".to_string())
}

pub(crate) fn should_forward_session_model_to_acp(engine: &str, model: &str) -> Option<String> {
    let adapter = crate::engines::get_adapter(engine);
    let sanitized = adapter.sanitize_model(model);
    if sanitized == "auto" {
        None
    } else {
        Some(sanitized)
    }
}

#[tauri::command]
pub async fn set_active_session_model(
    state: State<'_, AppState>,
    session_id: String,
    model: String,
) -> Result<String, String> {
    let active_engine = state
        .db
        .get_setting("active_cli_engine")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "gemini".to_string());
    let Some(sanitized) = should_forward_session_model_to_acp(&active_engine, &model) else {
        return Ok("auto".to_string());
    };

    if let Some(acp_sid) = state.acp_session.get_acp_session_id(&session_id) {
        let params = serde_json::json!({
            "sessionId": acp_sid,
            "modelId": sanitized
        });
        if let Err(err) = state
            .acp_session
            .send_request_with_response("session/set_model", params)
            .await
        {
            if !err.contains("stdin is not connected") {
                return Err(err);
            }
        }
    }

    Ok(sanitized)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuationResult {
    pub new_session: crate::database::Session,
    pub continuation_message: Message,
}

#[tauri::command]
pub async fn create_continuation_session(
    state: State<'_, AppState>,
    exhausted_session_id: String,
    workspace_path: Option<String>,
) -> Result<ContinuationResult, String> {
    let session = state
        .db
        .get_session(&exhausted_session_id)?
        .ok_or_else(|| format!("Session {} not found", exhausted_session_id))?;

    let messages = state.db.list_messages(&exhausted_session_id)?;

    // 1. Extract recent user goals
    let recent_user_prompts: Vec<String> = messages
        .iter()
        .filter(|m| m.role == "user")
        .rev()
        .take(3)
        .map(|m| {
            let trimmed = m.content.trim();
            let first_line = trimmed.lines().next().unwrap_or(trimmed);
            crate::commands::truncate_utf8_with_ellipsis(first_line, 100)
        })
        .collect();

    // 2. Extract touched files
    let ws_path = workspace_path.as_deref().map(std::path::Path::new);
    let touched_files = if let Some(ws) = ws_path {
        extract_files_from_messages(&messages, ws)
    } else {
        Vec::new()
    };

    // 3. Format structured brief
    let mut brief = format!(
        "### 🔄 Context Continuation Summary\n\n*This session was automatically continued from **{}** after reaching the 1,000,000 token context limit.*\n\n",
        session.title
    );

    if !recent_user_prompts.is_empty() {
        brief.push_str("#### Recent Objectives:\n");
        for p in recent_user_prompts.iter().rev() {
            brief.push_str(&format!("- {}\n", p));
        }
        brief.push('\n');
    }

    if !touched_files.is_empty() {
        brief.push_str("#### Modified & Inspected Files:\n");
        for f in touched_files.iter().take(10) {
            brief.push_str(&format!("- `{f}`\n"));
        }
        if touched_files.len() > 10 {
            brief.push_str(&format!("- *(and {} more files)*\n", touched_files.len() - 10));
        }
        brief.push('\n');
    }

    brief.push_str("---\n*All previous state is captured in your project files. You can continue working directly from here!*");

    // 4. Create new continuation session
    let continuation_title = if session.title.ends_with("(Continuation)") {
        format!("{} (Part 2)", session.title)
    } else {
        format!("{} (Continuation)", session.title)
    };

    let new_session = state.db.create_session(&session.workspace_id, &continuation_title)?;

    // 5. Save synthetic assistant message
    let continuation_message = Message {
        id: format!("msg-{}", Uuid::new_v4()),
        session_id: new_session.id.clone(),
        role: "assistant".to_string(),
        token_count: (brief.len() / 4) as i64,
        tool_calls_json: None,
        content: brief,
        acp_message_id: None,
        created_at: Utc::now().to_rfc3339(),
    };
    state.db.save_message(continuation_message.clone())?;

    // Clean up old ACP session mapping (close upstream session if supported + memory + DB binding) so new session creates fresh context
    state.acp_session.close_session_if_supported(&exhausted_session_id).await;
    let _ = state.db.update_session_acp_binding(&exhausted_session_id, None, None);

    Ok(ContinuationResult {
        new_session,
        continuation_message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::CliEngineAdapter;

    #[test]
    fn test_continuation_result_serialization() {
        let res = ContinuationResult {
            new_session: crate::database::Session {
                id: "sess-100".to_string(),
                workspace_id: "ws-1".to_string(),
                title: "Sprint 2 (Continuation)".to_string(),
                acp_session_id: None,
                acp_engine: None,
                created_at: "2026-10-28T12:00:00Z".to_string(),
                updated_at: "2026-10-28T12:00:00Z".to_string(),
            },
            continuation_message: Message {
                id: "msg-100".to_string(),
                session_id: "sess-100".to_string(),
                role: "assistant".to_string(),
                content: "Continuation brief".to_string(),
                tool_calls_json: None,
                token_count: 50,
                acp_message_id: None,
                created_at: "2026-10-28T12:00:00Z".to_string(),
            },
        };
        let serialized = serde_json::to_string(&res).unwrap();
        assert!(serialized.contains("newSession"));
        assert!(serialized.contains("continuationMessage"));
        assert!(serialized.contains("Sprint 2 (Continuation)"));
    }

    #[test]
    fn test_rewind_result_serialization() {
        let res = RewindResult {
            rewound_messages_count: 2,
            restored_files: vec!["src/main.rs".to_string()],
            previous_prompt: Some("Fix bug".to_string()),
        };
        let serialized = serde_json::to_string(&res).unwrap();
        assert!(serialized.contains("\"rewound_messages_count\":2"));
        assert!(serialized.contains("src/main.rs"));
        assert!(serialized.contains("Fix bug"));
    }

    #[test]
    fn test_resolve_git_context() {
        // Without tokens, returns input unchanged
        let raw = "Please explain the architecture";
        assert_eq!(resolve_git_context(raw, None), raw);

        // With @git:diff on None path
        let with_diff = "Review this: @git:diff";
        let resolved = resolve_git_context(with_diff, None);
        assert!(resolved.contains("[Context: Git Diff]"));

        // With @git:status
        let with_status = "Status: @git:status";
        let resolved_status = resolve_git_context(with_status, None);
        assert!(resolved_status.contains("[Context: Git Status]"));
    }

    #[test]
    fn test_resolve_git_context_multiple_tokens() {
        let prompt = "Please check: @git:diff and check status: @git:status for issues";
        let resolved = resolve_git_context(prompt, None);
        assert!(resolved.contains("[Context: Git Diff]"));
        assert!(resolved.contains("[Context: Git Status]"));
        assert!(resolved.contains("Please check:"));
        assert!(resolved.contains("and check status:"));
    }

    fn build_gemini_extra_args(model: &str, approval_mode: &str) -> Vec<String> {
        build_gemini_extra_args_with_options(model, approval_mode, false, None)
    }

    fn build_gemini_extra_args_with_options(
        model: &str,
        approval_mode: &str,
        sandbox: bool,
        additional_dirs: Option<&str>,
    ) -> Vec<String> {
        let mut args = crate::engines::GeminiEngineAdapter.build_acp_args(
            model,
            approval_mode,
            None,
            None,
            sandbox,
            additional_dirs,
        );
        args.push("--skip-trust".to_string());
        args
    }

    fn build_agy_extra_args(model: &str, approval_mode: &str, effort: Option<&str>) -> Vec<String> {
        build_agy_extra_args_with_options(model, approval_mode, effort, None, false, None)
    }

    fn build_agy_extra_args_with_options(
        model: &str,
        approval_mode: &str,
        effort: Option<&str>,
        agent_name: Option<&str>,
        sandbox: bool,
        additional_dirs: Option<&str>,
    ) -> Vec<String> {
        crate::engines::AgyEngineAdapter.build_acp_args(
            model,
            approval_mode,
            effort,
            agent_name,
            sandbox,
            additional_dirs,
        )
    }

    fn sanitize_model_for_engine(engine: &str, model: &str) -> String {
        crate::engines::get_adapter(engine).sanitize_model(model)
    }

    #[test]
    fn test_build_gemini_extra_args() {
        let args_auto_edit = build_gemini_extra_args("gemini-3.8-flash", "auto_edit");
        assert!(args_auto_edit.contains(&"--model".to_string()));
        assert!(args_auto_edit.contains(&"gemini-3.8-flash".to_string()));
        assert!(args_auto_edit.contains(&"--approval-mode".to_string()));
        assert!(args_auto_edit.contains(&"auto_edit".to_string()));
        assert!(args_auto_edit.contains(&"--skip-trust".to_string()));

        let args_yolo = build_gemini_extra_args("auto", "yolo");
        assert!(!args_yolo.contains(&"--model".to_string()));
        assert!(args_yolo.contains(&"--approval-mode".to_string()));
        assert!(args_yolo.contains(&"yolo".to_string()));
        assert!(args_yolo.contains(&"--skip-trust".to_string()));

        let args_default = build_gemini_extra_args("", "default");
        assert!(args_default.contains(&"--approval-mode".to_string()));
        assert!(args_default.contains(&"default".to_string()));

        let args_plan = build_gemini_extra_args("gemini-2.5-pro", "plan");
        assert!(args_plan.contains(&"--approval-mode".to_string()));
        assert!(args_plan.contains(&"plan".to_string()));
    }

    #[test]
    fn test_build_agy_extra_args() {
        let args_yolo = build_agy_extra_args("auto", "yolo", None);
        assert!(!args_yolo.contains(&"--model".to_string()));
        assert!(args_yolo.contains(&"--dangerously-skip-permissions".to_string()));

        let args_model = build_agy_extra_args("claude-sonnet-4-6", "auto_edit", Some("high"));
        assert!(args_model.contains(&"--model".to_string()));
        assert!(args_model.contains(&"claude-sonnet-4-6".to_string()));
        assert!(args_model.contains(&"--mode".to_string()));
        assert!(args_model.contains(&"accept-edits".to_string()));
        assert!(args_model.contains(&"--effort".to_string()));
        assert!(args_model.contains(&"high".to_string()));

        let args_plan = build_agy_extra_args("gemini-3.8-flash-high", "plan", None);
        assert!(args_plan.contains(&"--mode".to_string()));
        assert!(args_plan.contains(&"plan".to_string()));
    }

    #[test]
    fn test_sanitize_model_for_engine() {
        // Cross-engine fallback when switching from gemini to agy
        assert_eq!(sanitize_model_for_engine("agy", "gemini-2.5-pro"), "auto");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-3.5-flash"), "auto");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-3.8-flash"), "auto");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-1.5-pro"), "auto");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-3.1-pro-preview"), "auto");

        // Native agy models preserved
        assert_eq!(sanitize_model_for_engine("agy", "gemini-3.8-flash-high"), "gemini-3.8-flash-high");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-3.8-flash-medium"), "gemini-3.8-flash-medium");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-3.8-flash-low"), "gemini-3.8-flash-low");
        assert_eq!(sanitize_model_for_engine("agy", "claude-sonnet-4-6"), "claude-sonnet-4-6");
        assert_eq!(sanitize_model_for_engine("agy", "claude-opus-4-6-thinking"), "claude-opus-4-6-thinking");
        assert_eq!(sanitize_model_for_engine("agy", "gpt-oss-120b-medium"), "gpt-oss-120b-medium");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-4-argon"), "gemini-4-argon");
        assert_eq!(sanitize_model_for_engine("agy", "gemini-helium-high"), "gemini-helium-high");
        assert_eq!(sanitize_model_for_engine("agy", "auto"), "auto");
        assert_eq!(sanitize_model_for_engine("agy", ""), "auto");

        // Cross-engine fallback when switching from agy to gemini
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-3.8-flash-high"), "auto");
        assert_eq!(sanitize_model_for_engine("gemini", "claude-sonnet-4-6"), "auto");
        assert_eq!(sanitize_model_for_engine("gemini", "gpt-oss-120b-medium"), "auto");
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-4-argon"), "auto");
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-helium"), "auto");
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-helium-xhigh"), "auto");

        // Native gemini models preserved
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-2.5-pro"), "gemini-2.5-pro");
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-3.5-flash"), "gemini-3.5-flash");
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-3.8-flash"), "gemini-3.8-flash");
        assert_eq!(sanitize_model_for_engine("gemini", "gemma-4-31b-it"), "gemma-4-31b-it");
        assert_eq!(sanitize_model_for_engine("gemini", "auto"), "auto");

        // ACP session/set_model gating never forwards "auto"
        assert_eq!(should_forward_session_model_to_acp("gemini", "auto"), None);
        assert_eq!(should_forward_session_model_to_acp("agy", ""), None);
        assert_eq!(should_forward_session_model_to_acp("gemini", "claude-sonnet-4-6"), None);
        assert_eq!(
            should_forward_session_model_to_acp("gemini", "gemma-4-31b-it"),
            Some("gemma-4-31b-it".to_string())
        );
    }

    #[test]
    fn test_build_user_steering_prompt() {
        let plan_prompt = build_user_steering_prompt("focus on frontend", true);
        assert!(plan_prompt.contains("focus on frontend"));
        assert!(plan_prompt.contains("Re-evaluate the active plan"));

        let general_prompt = build_user_steering_prompt("stop counting", false);
        assert!(general_prompt.contains("stop counting"));
        assert!(!general_prompt.contains("Re-evaluate the active plan"));
        assert!(general_prompt.contains("Please adapt your execution"));
    }

    #[test]
    fn test_active_child_pid_guard_prevents_stale_reaping() {
        // Test that an old process PID doesn't match a new process PID
        let old_pid: u32 = 1234;
        let new_pid: u32 = 5678;

        // When switching from Workspace 1 (YOLO) to Workspace 2 (Ask),
        // the active child PID changes. An EOF event from old_pid must be rejected.
        let active_pid_option = Some(new_pid);
        let is_still_active = match active_pid_option {
            Some(pid) => pid == old_pid,
            None => false,
        };

        assert!(!is_still_active, "Old PID must not match active PID when new child was spawned");

        // When the active PID matches the running child PID, it is recognized as active
        let is_active_for_current = match active_pid_option {
            Some(pid) => pid == new_pid,
            None => false,
        };
        assert!(is_active_for_current, "Current PID must match active PID");
    }

    #[test]
    fn test_extract_files_from_messages_isolation() {
        let temp_dir = std::env::temp_dir().join(format!("test_isolation_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let file2 = temp_dir.join("test2.abc");
        let file3 = temp_dir.join("test3.abc");
        std::fs::write(&file2, "content 2").unwrap();
        std::fs::write(&file3, "content 3").unwrap();

        let turn2_user = Message {
            id: "msg-user-2".to_string(),
            session_id: "sess-1".to_string(),
            role: "user".to_string(),
            content: "Hi,\nCreate a dummy file test3.abc".to_string(),
            tool_calls_json: None,
            token_count: 10,
            acp_message_id: None,
            created_at: "2026-10-25T10:02:00Z".to_string(),
        };

        let turn2_assistant = Message {
            id: "msg-assistant-2".to_string(),
            session_id: "sess-1".to_string(),
            role: "assistant".to_string(),
            content: "I have created test3.abc for you.".to_string(),
            tool_calls_json: Some(serde_json::json!([
                {
                    "tool_name": "write_file",
                    "parameters": { "filePath": "test3.abc" },
                    "summary": "Edited: test3.abc"
                }
            ]).to_string()),
            token_count: 20,
            acp_message_id: None,
            created_at: "2026-10-25T10:02:05Z".to_string(),
        };

        let turn2_messages = vec![turn2_user, turn2_assistant];
        let extracted = extract_files_from_messages(&turn2_messages, &temp_dir);

        assert!(extracted.contains(&"test3.abc".to_string()));
        assert!(!extracted.contains(&"test2.abc".to_string()));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_extended_engine_flags_and_sanitization() {
        // agy: --mode auto, --sandbox, --agent, repeatable --add-dir, --effort
        let agy_args = build_agy_extra_args_with_options(
            "gemini-4-hydrogen-high",
            "auto",
            Some("xhigh"),
            Some("architect"),
            true,
            Some("C:\\Shared; ../common\nD:\\Libs"),
        );
        assert!(agy_args.windows(2).any(|w| w == ["--mode", "auto"]));
        assert!(agy_args.windows(2).any(|w| w == ["--effort", "xhigh"]));
        assert!(agy_args.windows(2).any(|w| w == ["--agent", "architect"]));
        assert!(agy_args.contains(&"--sandbox".to_string()));
        assert_eq!(agy_args.windows(2).filter(|w| w[0] == "--add-dir").count(), 3);

        // gemini: "auto" safely maps to auto_edit; --sandbox and --include-directories allowed; never passes --effort/--agent
        let gemini_args = build_gemini_extra_args_with_options(
            "gemini-3.5-flash",
            "auto",
            true,
            Some("C:\\Shared, ../common"),
        );
        assert!(gemini_args.windows(2).any(|w| w == ["--approval-mode", "auto_edit"]));
        assert!(gemini_args.contains(&"--sandbox".to_string()));
        assert_eq!(gemini_args.windows(2).filter(|w| w[0] == "--include-directories").count(), 2);
        assert!(!gemini_args.contains(&"--effort".to_string()));
        assert!(!gemini_args.contains(&"--agent".to_string()));
        assert!(!gemini_args.contains(&"--add-dir".to_string()));

        // Orchestrator & thinking-suffix fallback on Gemini engine
        assert_eq!(sanitize_model_for_engine("gemini", "orchestrator"), "auto");
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-4"), "auto");
        assert_eq!(sanitize_model_for_engine("gemini", "gemini-4-hydrogen-xhigh"), "auto");
        assert_eq!(sanitize_model_for_engine("agy", "orchestrator"), "orchestrator");
    }

    #[test]
    fn test_build_resume_fallback_context_prefix_bounds_and_order() {
        let msgs = vec![
            Message {
                id: "m1".to_string(),
                session_id: "s1".to_string(),
                role: "user".to_string(),
                content: "First question about architecture".to_string(),
                tool_calls_json: None,
                token_count: 10,
                acp_message_id: None,
                created_at: "2026-01-01T00:00:00Z".to_string(),
            },
            Message {
                id: "m2".to_string(),
                session_id: "s1".to_string(),
                role: "assistant".to_string(),
                content: "Answer explaining Tauri backend".to_string(),
                tool_calls_json: None,
                token_count: 20,
                acp_message_id: None,
                created_at: "2026-01-01T00:01:00Z".to_string(),
            },
            Message {
                id: "m3-current".to_string(),
                session_id: "s1".to_string(),
                role: "user".to_string(),
                content: "Current new question".to_string(),
                tool_calls_json: None,
                token_count: 5,
                acp_message_id: None,
                created_at: "2026-01-01T00:02:00Z".to_string(),
            },
        ];

        let prefix = build_resume_fallback_context_prefix(&msgs, "m3-current", 6000)
            .expect("expected non-empty recovered prefix");
        assert!(prefix.contains("[User]: First question about architecture"));
        assert!(prefix.contains("[Assistant]: Answer explaining Tauri backend"));
        assert!(!prefix.contains("Current new question"));

        // Verify ordering: earlier user turn appears before assistant reply
        let idx_user = prefix.find("[User]: First question").unwrap();
        let idx_asst = prefix.find("[Assistant]: Answer explaining").unwrap();
        assert!(idx_user < idx_asst);

        // Verify empty prior history (only current message exists) returns None
        let only_current = vec![msgs[2].clone()];
        assert!(build_resume_fallback_context_prefix(&only_current, "m3-current", 6000).is_none());

        // Verify character budget truncation prefers most recent prior turns chronologically
        let huge_msgs = vec![
            Message {
                id: "m-old".to_string(),
                session_id: "s1".to_string(),
                role: "user".to_string(),
                content: "Old turn that should be dropped".to_string(),
                tool_calls_json: None,
                token_count: 10,
                acp_message_id: None,
                created_at: "2026-01-01T00:00:00Z".to_string(),
            },
            Message {
                id: "m-mid".to_string(),
                session_id: "s1".to_string(),
                role: "assistant".to_string(),
                content: "A".repeat(400),
                tool_calls_json: None,
                token_count: 100,
                acp_message_id: None,
                created_at: "2026-01-01T00:01:00Z".to_string(),
            },
            Message {
                id: "m-recent".to_string(),
                session_id: "s1".to_string(),
                role: "user".to_string(),
                content: "Recent prior question".to_string(),
                tool_calls_json: None,
                token_count: 10,
                acp_message_id: None,
                created_at: "2026-01-01T00:02:00Z".to_string(),
            },
        ];
        let bounded = build_resume_fallback_context_prefix(&huge_msgs, "cur", 60)
            .expect("expected bounded prefix");
        assert!(bounded.contains("Recent prior question"));
        assert!(!bounded.contains("Old turn that should be dropped"));
    }

    #[test]
    fn test_image_dimension_cap_and_multimodal_attachments() {
        // Valid 100x200 PNG IHDR
        let mut ok_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        ok_png.extend_from_slice(&100u32.to_be_bytes());
        ok_png.extend_from_slice(&200u32.to_be_bytes());
        assert_eq!(check_image_dimensions_within_limit(&ok_png, "image/png", 32_768).unwrap(), (100, 200));

        // Oversized 32,769px PNG must be rejected
        let mut huge_png = ok_png.clone();
        huge_png[16..20].copy_from_slice(&32_769u32.to_be_bytes());
        assert!(check_image_dimensions_within_limit(&huge_png, "image/png", 32_768).is_err());

        // Truncated header rejected
        assert!(check_image_dimensions_within_limit(&[0x89, b'P', b'N'], "image/png", 32_768).is_err());

        // Valid 64x32 GIF89a header
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&64u16.to_le_bytes());
        gif.extend_from_slice(&32u16.to_le_bytes());
        assert_eq!(check_image_dimensions_within_limit(&gif, "image/gif", 32_768).unwrap(), (64, 32));

        // Valid 800x600 JPEG SOF0 header
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x02, 0x58, 0x03, 0x20, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9];
        assert_eq!(check_image_dimensions_within_limit(&jpeg, "image/jpeg", 32_768).unwrap(), (800, 600));

        // Valid 320x240 WebP VP8X header
        let mut webp = Vec::new();
        webp.extend_from_slice(b"RIFF");
        webp.extend_from_slice(&26u32.to_le_bytes());
        webp.extend_from_slice(b"WEBP");
        webp.extend_from_slice(b"VP8X");
        webp.extend_from_slice(&10u32.to_le_bytes());
        webp.extend_from_slice(&[0u8; 4]);
        let w_m1 = (320u32 - 1).to_le_bytes();
        let h_m1 = (240u32 - 1).to_le_bytes();
        webp.extend_from_slice(&w_m1[..3]);
        webp.extend_from_slice(&h_m1[..3]);
        assert_eq!(check_image_dimensions_within_limit(&webp, "image/webp", 32_768).unwrap(), (320, 240));

        // Valid HEIC / HEIF ISO-BMFF ftyp headers (agy 1.6.5+)
        let mut heic = Vec::new();
        heic.extend_from_slice(&20u32.to_be_bytes());
        heic.extend_from_slice(b"ftypheic");
        heic.extend_from_slice(&0u32.to_be_bytes());
        heic.extend_from_slice(b"mif1");
        assert_eq!(check_image_dimensions_within_limit(&heic, "image/heic", 32_768).unwrap(), (0, 0));

        let mut heif_compat = Vec::new();
        heif_compat.extend_from_slice(&20u32.to_be_bytes());
        heif_compat.extend_from_slice(b"ftypmp41");
        heif_compat.extend_from_slice(&0u32.to_be_bytes());
        heif_compat.extend_from_slice(b"heix");
        assert_eq!(check_image_dimensions_within_limit(&heif_compat, "image/heif", 32_768).unwrap(), (0, 0));
        assert!(check_image_dimensions_within_limit(b"not-a-valid-heic-file", "image/heic", 32_768).is_err());

        // CSV, PDF blob, audio, and HEIC image block generation gated by AgentCapabilitiesState
        let tmp_dir = std::env::temp_dir().join(format!("gemini_desktop_mm_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let heic_path = tmp_dir.join("photo.heic");
        std::fs::write(&heic_path, &heic).unwrap();
        let mut img_caps = crate::acp_client::AgentCapabilitiesState::default();
        img_caps.supports_image = true;
        let heic_block = build_attachment_acp_block(
            &PromptAttachment { path: heic_path.to_string_lossy().to_string(), mime_type: None, name: None },
            &img_caps,
        ).expect("heic attachment should serialize when image capability is enabled");
        assert_eq!(heic_block["type"], "image");
        assert_eq!(heic_block["mimeType"], "image/heic");
        let csv_path = tmp_dir.join("metrics.csv");
        let pdf_path = tmp_dir.join("spec.pdf");
        let mp3_path = tmp_dir.join("voice.mp3");
        std::fs::write(&csv_path, "col1,col2\n1,2\n").unwrap();
        std::fs::write(&pdf_path, b"%PDF-1.4\n...").unwrap();
        std::fs::write(&mp3_path, b"ID3\x03\x00\x00\x00").unwrap();

        let mut caps = crate::acp_client::AgentCapabilitiesState::default();
        assert!(build_attachment_acp_block(
            &PromptAttachment { path: mp3_path.to_string_lossy().to_string(), mime_type: None, name: None },
            &caps,
        ).is_none());

        caps.supports_embedded_context = true;
        caps.supports_audio = true;
        let csv_block = build_attachment_acp_block(
            &PromptAttachment { path: csv_path.to_string_lossy().to_string(), mime_type: None, name: Some("metrics.csv".to_string()) },
            &caps,
        ).expect("expected csv resource block");
        assert_eq!(csv_block["type"], "resource");
        assert_eq!(csv_block["resource"]["mimeType"], "text/csv");

        let pdf_block = build_attachment_acp_block(
            &PromptAttachment { path: pdf_path.to_string_lossy().to_string(), mime_type: None, name: Some("spec.pdf".to_string()) },
            &caps,
        ).expect("expected pdf blob resource block");
        assert_eq!(pdf_block["type"], "resource");
        assert_eq!(pdf_block["resource"]["mimeType"], "application/pdf");
        assert!(pdf_block["resource"]["blob"].as_str().is_some());

        let audio_block = build_attachment_acp_block(
            &PromptAttachment { path: mp3_path.to_string_lossy().to_string(), mime_type: None, name: Some("voice.mp3".to_string()) },
            &caps,
        ).expect("expected audio block");
        assert_eq!(audio_block["type"], "audio");
        assert_eq!(audio_block["mimeType"], "audio/mpeg");

        // Video attachment support (agy 1.5.27) + zero-duration MP4/MOV rejection (agy 1.5.31)
        let mut valid_mp4 = Vec::new();
        valid_mp4.extend_from_slice(&16u32.to_be_bytes());
        valid_mp4.extend_from_slice(b"ftypmp42");
        valid_mp4.extend_from_slice(&[0u8; 4]);
        let mut mvhd_box = vec![0u8; 28];
        mvhd_box[0..4].copy_from_slice(&28u32.to_be_bytes());
        mvhd_box[4..8].copy_from_slice(b"mvhd");
        mvhd_box[24..28].copy_from_slice(&5000u32.to_be_bytes());
        let mut moov_box = Vec::new();
        moov_box.extend_from_slice(&((8 + mvhd_box.len()) as u32).to_be_bytes());
        moov_box.extend_from_slice(b"moov");
        moov_box.extend_from_slice(&mvhd_box);
        valid_mp4.extend_from_slice(&moov_box);

        let valid_mp4_path = tmp_dir.join("clip.mp4");
        std::fs::write(&valid_mp4_path, &valid_mp4).unwrap();
        let video_block = build_attachment_acp_block_checked(
            &PromptAttachment { path: valid_mp4_path.to_string_lossy().to_string(), mime_type: None, name: Some("clip.mp4".to_string()) },
            &caps,
        ).unwrap().expect("expected video resource block");
        assert_eq!(video_block["type"], "resource");
        assert_eq!(video_block["resource"]["mimeType"], "video/mp4");
        assert!(video_block["resource"]["blob"].as_str().is_some());

        let mut zero_mp4 = Vec::new();
        zero_mp4.extend_from_slice(&16u32.to_be_bytes());
        zero_mp4.extend_from_slice(b"ftypmp42");
        zero_mp4.extend_from_slice(&[0u8; 4]);
        let mut zero_mvhd = vec![0u8; 28];
        zero_mvhd[0..4].copy_from_slice(&28u32.to_be_bytes());
        zero_mvhd[4..8].copy_from_slice(b"mvhd");
        let mut zero_moov = Vec::new();
        zero_moov.extend_from_slice(&((8 + zero_mvhd.len()) as u32).to_be_bytes());
        zero_moov.extend_from_slice(b"moov");
        zero_moov.extend_from_slice(&zero_mvhd);
        zero_mp4.extend_from_slice(&zero_moov);

        let zero_mp4_path = tmp_dir.join("empty.mp4");
        std::fs::write(&zero_mp4_path, &zero_mp4).unwrap();
        assert!(build_attachment_acp_block_checked(
            &PromptAttachment { path: zero_mp4_path.to_string_lossy().to_string(), mime_type: None, name: Some("empty.mp4".to_string()) },
            &caps,
        ).is_err());

        let mut frag_moov = Vec::new();
        let mvex_box = [0, 0, 0, 8, b'm', b'v', b'e', b'x'];
        frag_moov.extend_from_slice(&((8 + zero_mvhd.len() + mvex_box.len()) as u32).to_be_bytes());
        frag_moov.extend_from_slice(b"moov");
        frag_moov.extend_from_slice(&zero_mvhd);
        frag_moov.extend_from_slice(&mvex_box);
        let mut frag_mp4 = Vec::new();
        frag_mp4.extend_from_slice(&16u32.to_be_bytes());
        frag_mp4.extend_from_slice(b"ftypmp42");
        frag_mp4.extend_from_slice(&[0u8; 4]);
        frag_mp4.extend_from_slice(&frag_moov);
        assert!(check_mp4_mov_non_zero_duration(&frag_mp4).is_ok());

        // Large text (>512 KiB) and large binary doc (>8 MiB) fall back cleanly to Ok(None) for @path mention
        let big_txt = tmp_dir.join("large_log.txt");
        std::fs::write(&big_txt, "x".repeat(520 * 1024)).unwrap();
        let big_txt_block = build_attachment_acp_block_checked(
            &PromptAttachment { path: big_txt.to_string_lossy().to_string(), mime_type: None, name: Some("large_log.txt".to_string()) },
            &caps,
        ).unwrap();
        assert!(big_txt_block.is_none());

        let big_pdf = tmp_dir.join("large_manual.pdf");
        std::fs::write(&big_pdf, vec![b'P'; 8 * 1024 * 1024 + 10]).unwrap();
        let big_pdf_block = build_attachment_acp_block_checked(
            &PromptAttachment { path: big_pdf.to_string_lossy().to_string(), mime_type: None, name: Some("large_manual.pdf".to_string()) },
            &caps,
        ).unwrap();
        assert!(big_pdf_block.is_none());

        let big_mp4 = tmp_dir.join("large_clip.mp4");
        std::fs::write(&big_mp4, vec![0x41u8; 8 * 1024 * 1024 + 10]).unwrap();
        let big_mp4_block = build_attachment_acp_block_checked(
            &PromptAttachment { path: big_mp4.to_string_lossy().to_string(), mime_type: None, name: Some("large_clip.mp4".to_string()) },
            &caps,
        ).unwrap();
        assert!(big_mp4_block.is_none());

        // OpenDocument support (agy 1.6.1 multimodal read_file alignment)
        for (fname, expected_mime) in [
            ("notes.odt", "application/vnd.oasis.opendocument.text"),
            ("budget.ods", "application/vnd.oasis.opendocument.spreadsheet"),
            ("deck.odp", "application/vnd.oasis.opendocument.presentation"),
        ] {
            let od_path = tmp_dir.join(fname);
            std::fs::write(&od_path, b"PK\x03\x04od-stub").unwrap();
            let od_block = build_attachment_acp_block_checked(
                &PromptAttachment { path: od_path.to_string_lossy().to_string(), mime_type: None, name: Some(fname.to_string()) },
                &caps,
            ).unwrap().expect("expected OpenDocument resource block");
            assert_eq!(od_block["resource"]["mimeType"], expected_mime);
        }

        // Media-only ACP prompt omits blank text block while text+media and text-only preserve expected shape
        let media_only = build_acp_prompt_blocks("   ", vec![audio_block.clone()]);
        assert_eq!(media_only.len(), 1);
        assert_eq!(media_only[0]["type"], "audio");
        let text_and_media = build_acp_prompt_blocks("Transcribe this", vec![audio_block]);
        assert_eq!(text_and_media.len(), 2);
        assert_eq!(text_and_media[0]["type"], "text");
        let empty_without_media = build_acp_prompt_blocks("", Vec::new());
        assert_eq!(empty_without_media.len(), 1);
        assert_eq!(empty_without_media[0]["type"], "text");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_collect_rewind_target_files_preserves_porcelain_col1_and_ignores_prose() {
        let tmp_dir = std::env::temp_dir().join(format!("gemini_rewind_targets_{}", Uuid::new_v4()));
        std::fs::create_dir_all(tmp_dir.join("src")).unwrap();
        let edited_file = tmp_dir.join("src").join("app.rs");
        let prose_file = tmp_dir.join("package.json");
        std::fs::write(&edited_file, "fn main() {}\n").unwrap();
        std::fs::write(&prose_file, "{}").unwrap();

        let msgs = vec![
            Message {
                id: "m1".to_string(),
                session_id: "s1".to_string(),
                role: "user".to_string(),
                content: "Check package.json and update readme".to_string(),
                tool_calls_json: None,
                token_count: 10,
                acp_message_id: None,
                created_at: "2020-01-01T00:00:00Z".to_string(),
            },
            Message {
                id: "m2".to_string(),
                session_id: "s1".to_string(),
                role: "assistant".to_string(),
                content: "I compared package.json only.".to_string(),
                tool_calls_json: Some(
                    serde_json::json!([
                        { "tool_name": "read_file", "parameters": { "filePath": "package.json" } }
                    ])
                    .to_string(),
                ),
                token_count: 10,
                acp_message_id: None,
                created_at: "2020-01-01T00:00:05Z".to_string(),
            },
        ];

        // Leading space in `" M src/app.rs"` MUST NOT be stripped before slicing column 3
        let porcelain = " M src/app.rs\n";
        let targets = collect_rewind_target_files(&tmp_dir, &tmp_dir, &msgs, Some(porcelain));
        assert!(
            targets.contains(&"src/app.rs".to_string()),
            "Expected full 'src/app.rs', got {:?}",
            targets
        );
        assert!(
            !targets.contains(&"rc/app.rs".to_string()),
            "Corrupted porcelain slice must not appear: {:?}",
            targets
        );
        assert!(
            !targets.contains(&"package.json".to_string()),
            "Read-only tool and prose mentions must not be queued for code revert: {:?}",
            targets
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
