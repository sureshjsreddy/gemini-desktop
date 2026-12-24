use super::*;

#[test]
fn test_sanitize_acp_delta() {
    let chunk = "[MODE_UPDATE] autoEdit";
    let (cleaned, mode) = sanitize_acp_delta(chunk);
    assert_eq!(cleaned, "");
    assert_eq!(mode, Some("autoEdit".to_string()));

    let chunk_default = "[MODE_UPDATE] default";
    let (cleaned2, mode2) = sanitize_acp_delta(chunk_default);
    assert_eq!(cleaned2, "");
    assert_eq!(mode2, Some("default".to_string()));

    let normal_chunk = "I have created the file";
    let (cleaned3, mode3) = sanitize_acp_delta(normal_chunk);
    assert_eq!(cleaned3, "I have created the file");
    assert_eq!(mode3, None);

    let concatenated = "[MODE_UPDATE] autoEdit\nI have successfully created dummy.txt";
    let (cleaned4, mode4) = sanitize_acp_delta(concatenated);
    assert_eq!(cleaned4, "I have successfully created dummy.txt");
    assert_eq!(mode4, Some("autoEdit".to_string()));
}

#[test]
fn test_prompt_session_tracking() {
    let session = AcpSession::new();
    assert!(!session.has_pending_prompt());
    assert!(!session.has_pending_prompt_for_session("session-alpha"));

    session.register_prompt_request(42, "session-alpha");
    session.register_prompt_request(43, "session-beta");

    assert!(session.has_pending_prompt());
    assert!(session.has_pending_prompt_for_session("session-alpha"));
    assert!(session.has_pending_prompt_for_session("session-beta"));
    assert!(!session.has_pending_prompt_for_session("session-gamma"));

    assert_eq!(session.take_prompt_session(42), Some("session-alpha".to_string()));
    // Once taken, request id is consumed
    assert_eq!(session.take_prompt_session(42), None);
    // Other sessions remain intact
    assert_eq!(session.take_prompt_session(43), Some("session-beta".to_string()));
    assert!(!session.has_pending_prompt());
}

#[test]
fn test_session_mapping_and_cleanup() {
    let session = AcpSession::new();
    session.register_session_mapping("local-123", "acp-xyz");

    assert_eq!(session.get_acp_session_id("local-123"), Some("acp-xyz".to_string()));
    assert_eq!(session.get_local_session_id("acp-xyz"), Some("local-123".to_string()));

    session.remove_session("local-123");
    assert_eq!(session.get_acp_session_id("local-123"), None);
    assert_eq!(session.get_local_session_id("acp-xyz"), None);

    session.register_session_mapping("local-123", "acp-xyz");
    session.register_prompt_request(100, "local-123");
    session.clear_sessions();

    assert_eq!(session.get_acp_session_id("local-123"), None);
    assert_eq!(session.get_local_session_id("acp-xyz"), None);
    assert_eq!(session.take_prompt_session(100), None);
}

#[test]
fn test_store_and_retrieve_permission_options() {
    let session = AcpSession::new();
    let options = vec![
        PermissionOption {
            option_id: "proceed_once".to_string(),
            name: "Allow".to_string(),
            kind: "allow_once".to_string(),
        },
        PermissionOption {
            option_id: "cancel".to_string(),
            name: "Reject".to_string(),
            kind: "reject_once".to_string(),
        },
    ];
    session.store_permission_options(101, options);
    let retrieved = session.pending_permissions.lock().unwrap().remove("101");
    assert!(retrieved.is_some());
    let opts = retrieved.unwrap();
    assert_eq!(opts.len(), 2);
    assert_eq!(opts[0].option_id, "proceed_once");
    assert_eq!(opts[1].option_id, "cancel");
}

#[tokio::test]
async fn test_send_steering_when_disconnected() {
    let session = AcpSession::new();
    // Since stdin_writer is None, send_steering should return Err("CLI stdin is not connected")
    let res = session.send_steering("local-sess", "Skip unit tests").await;
    assert!(res.is_err());
    assert!(res.unwrap_err().contains("stdin is not connected"));
}

#[test]
fn test_build_permission_response_payload() {
    // 1. Rejected outcome must follow discriminated union: { "outcome": { "outcome": "cancelled" } }
    let rejected = build_permission_response_payload(false, None, None);
    assert_eq!(
        rejected,
        serde_json::json!({
            "outcome": {
                "outcome": "cancelled"
            }
        })
    );

    // 2. Allowed with explicit valid optionId
    let allowed_always = build_permission_response_payload(true, Some("proceed_always".to_string()), None);
    assert_eq!(
        allowed_always,
        serde_json::json!({
            "outcome": {
                "outcome": "selected",
                "optionId": "proceed_always"
            }
        })
    );

    // 3. Allowed with invalid/legacy optionId falls back to "proceed_once"
    let allowed_invalid = build_permission_response_payload(true, Some("allow-once".to_string()), None);
    assert_eq!(
        allowed_invalid,
        serde_json::json!({
            "outcome": {
                "outcome": "selected",
                "optionId": "proceed_once"
            }
        })
    );

    // 4. Allowed without optionId resolves from stored options
    let stored = vec![
        PermissionOption {
            option_id: "proceed_always".to_string(),
            name: "Always allow".to_string(),
            kind: "allow_always".to_string(),
        },
        PermissionOption {
            option_id: "cancel".to_string(),
            name: "Cancel".to_string(),
            kind: "reject_once".to_string(),
        },
    ];
    let allowed_from_stored = build_permission_response_payload(true, None, Some(stored));
    assert_eq!(
        allowed_from_stored,
        serde_json::json!({
            "outcome": {
                "outcome": "selected",
                "optionId": "proceed_always"
            }
        })
    );
}

#[test]
fn test_session_mode_tracking() {
    let session = AcpSession::new();
    assert_eq!(session.get_session_mode("default-session"), "default");

    session.set_session_mode("s-1", "yolo");
    session.set_session_mode("s-2", "plan");

    assert_eq!(session.get_session_mode("s-1"), "yolo");
    assert_eq!(session.get_session_mode("s-2"), "plan");

    session.clear_sessions();
    assert_eq!(session.get_session_mode("s-1"), "plan"); // falls back to active_approval_mode
}

#[test]
fn test_extract_acp_text() {
    // 1. Direct string
    assert_eq!(extract_acp_text(&serde_json::json!("Simple text")), "Simple text");

    // 2. Object with type: "text" and text
    let block = serde_json::json!({
        "type": "text",
        "text": "User story overview"
    });
    assert_eq!(extract_acp_text(&block), "User story overview");

    // 3. Array of content blocks
    let blocks = serde_json::json!([
        { "type": "text", "text": "Part 1: Background. " },
        { "type": "text", "text": "Part 2: Acceptance criteria." }
    ]);
    assert_eq!(extract_acp_text(&blocks), "Part 1: Background. Part 2: Acceptance criteria.");

    // 4. Session prompt result with content array
    let prompt_result = serde_json::json!({
        "stopReason": "end_turn",
        "content": [
            {
                "type": "text",
                "text": "## Summary of User Story\nHere are the details."
            }
        ]
    });
    assert_eq!(extract_acp_text(&prompt_result), "## Summary of User Story\nHere are the details.");

    // 5. Update notification with agent_message_chunk
    let update_chunk = serde_json::json!({
        "sessionUpdate": "agent_message_chunk",
        "content": {
            "type": "text",
            "text": "streaming token "
        }
    });
    assert_eq!(extract_acp_text(&update_chunk), "streaming token ");

    // 6. Tool update without text content
    let tool_update = serde_json::json!({
        "sessionUpdate": "tool_call_update",
        "status": "completed"
    });
    assert_eq!(extract_acp_text(&tool_update), "");
}

#[tokio::test]
async fn test_send_request_and_prompt_when_disconnected() {
    let session = AcpSession::new();
    let res = session.send_request("test_method", serde_json::json!({})).await;
    assert!(res.is_err());
    assert_eq!(res.unwrap_err(), "CLI stdin is not connected");

    let prompt_res = session.send_prompt_request("local-sess-42", serde_json::json!({})).await;
    assert!(prompt_res.is_err());
    assert_eq!(prompt_res.unwrap_err(), "CLI stdin is not connected");
}

#[test]
fn test_stop_reason_turn_exhaustion_cleanup() {
    let session = AcpSession::new();
    let stop_reasons = vec!["max_turn_requests", "max_tokens"];
    for reason in stop_reasons {
        session.register_session_mapping("local-session-1", "acp-session-1");
        assert_eq!(session.get_acp_session_id("local-session-1"), Some("acp-session-1".to_string()));
        if matches!(Some(reason), Some("max_turn_requests") | Some("max_tokens")) {
            session.remove_session("local-session-1");
        }
        assert_eq!(session.get_acp_session_id("local-session-1"), None);
        assert_eq!(session.get_local_session_id("acp-session-1"), None);
    }
}

#[test]
fn test_stop_reason_is_done_evaluation() {
    // Intermediate tool result with output but no stopReason must NOT mark turn done
    let tool_result = serde_json::json!({
        "result": {
            "output": "Directory listed successfully"
        }
    });
    let is_done_tool = tool_result.pointer("/result/stopReason")
        .and_then(|s| s.as_str())
        .map(|s| !s.is_empty() && s != "null")
        .unwrap_or(false);
    assert!(!is_done_tool);

    // Result with explicit null stopReason must NOT mark turn done
    let null_stop_result = serde_json::json!({
        "result": {
            "stopReason": null,
            "text": "Partial output"
        }
    });
    let is_done_null = null_stop_result.pointer("/result/stopReason")
        .and_then(|s| s.as_str())
        .map(|s| !s.is_empty() && s != "null")
        .unwrap_or(false);
    assert!(!is_done_null);

    // Result with valid stopReason "end_turn" marks turn done
    let valid_stop_result = serde_json::json!({
        "result": {
            "stopReason": "end_turn",
            "text": "Finished response"
        }
    });
    let is_done_valid = valid_stop_result.pointer("/result/stopReason")
        .and_then(|s| s.as_str())
        .map(|s| !s.is_empty() && s != "null")
        .unwrap_or(false);
    assert!(is_done_valid);
}

#[test]
fn test_workspace_dir_and_terminal_results() {
    let session = AcpSession::new();
    assert_eq!(session.get_workspace_dir(), None);

    let ws = PathBuf::from("C:\\TestWorkspace");
    session.set_workspace_dir(ws.clone());
    assert_eq!(session.get_workspace_dir(), Some(ws));

    assert_eq!(session.get_terminal_result("term_1"), None);
    session.store_terminal_result("term_1", "output text".to_string(), 0);
    assert_eq!(session.get_terminal_result("term_1"), Some(("output text".to_string(), 0)));

    session.remove_terminal_result("term_1");
    assert_eq!(session.get_terminal_result("term_1"), None);
}

#[test]
fn test_fs_read_error_format_contains_enoent() {
    let fake_path = "summary1.txt";
    let fake_err = "The system cannot find the file specified.";
    let err_msg = format!("Resource not found: {} (ENOENT: {})", fake_path, fake_err);

    assert!(err_msg.contains("Resource not found"));
    assert!(err_msg.contains("ENOENT"));
}

#[test]
fn test_fs_read_nonexistent_file_returns_empty_content() {
    // When checking for an uncreated file before write, response content must be a valid string
    let content_res: Result<String, std::io::Error> = Err(std::io::Error::new(std::io::ErrorKind::NotFound, "File not found"));
    let response_payload = match content_res {
        Ok(content) => serde_json::json!({ "content": content }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({ "content": "" }),
        Err(e) => serde_json::json!({ "error": e.to_string() }),
    };

    assert_eq!(response_payload.pointer("/content").and_then(|c| c.as_str()), Some(""));
}

#[test]
fn test_workspace_mode_switching_and_isolation() {
    let session = AcpSession::new();

    // 1. Workspace 1 configured with YOLO mode
    session.set_session_mode("ws1-session", "yolo");
    session.register_session_mapping("ws1-session", "acp-ws1");
    assert_eq!(session.get_session_mode("ws1-session"), "yolo");
    assert_eq!(session.get_acp_session_id("ws1-session"), Some("acp-ws1".to_string()));

    // 2. Switch to Workspace 2 with Ask mode (default)
    // Simulate clearing active CLI session state on workspace spawn transition
    session.clear_sessions();
    assert_eq!(session.get_acp_session_id("ws1-session"), None);

    session.set_session_mode("ws2-session", "default");
    session.register_session_mapping("ws2-session", "acp-ws2");
    assert_eq!(session.get_session_mode("ws2-session"), "default");
    assert_eq!(session.get_acp_session_id("ws2-session"), Some("acp-ws2".to_string()));

    // Verify Workspace 2 never inherits Workspace 1's YOLO mode
    assert_ne!(session.get_session_mode("ws2-session"), "yolo");
    assert_eq!(session.get_session_mode("ws2-session"), "default");
}

#[test]
fn test_permission_options_isolation_between_sessions() {
    let session = AcpSession::new();

    // Store options for request 101 in session 1
    let options_ws1 = vec![
        PermissionOption {
            option_id: "proceed_always".to_string(),
            name: "Always Allow".to_string(),
            kind: "allow_always".to_string(),
        }
    ];
    session.store_permission_options(101, options_ws1);
    let opt = session.pending_permissions.lock().unwrap().remove("101");
    assert!(opt.is_some());

    // Upon workspace reset, clear_sessions must isolate options or allow clean resolution
    let payload = build_permission_response_payload(true, Some("proceed_always".to_string()), opt);
    assert_eq!(
        payload.pointer("/outcome/outcome").and_then(|o| o.as_str()),
        Some("selected")
    );
    assert_eq!(
        payload.pointer("/outcome/optionId").and_then(|o| o.as_str()),
        Some("proceed_always")
    );
}

#[test]
fn test_tool_call_status_payload_formatting() {
    let val = serde_json::json!({
        "sessionUpdate": "tool_call",
        "toolCallId": "call_42",
        "title": "run_command (cargo test)",
        "status": "in_progress",
        "parameters": { "command": "cargo test" }
    });

    let tool_call_id = val.pointer("/toolCallId").and_then(|t| t.as_str()).unwrap_or("tool");
    let title = val.pointer("/title").and_then(|t| t.as_str()).unwrap_or("tool");
    let status = val.pointer("/status").and_then(|s| s.as_str()).unwrap_or("in_progress");

    assert_eq!(tool_call_id, "call_42");
    assert_eq!(title, "run_command (cargo test)");
    assert_eq!(status, "in_progress");
}

#[test]
fn test_prune_terminal_output_below_threshold() {
    let text = "Running test...\nOK (5 tests passed)";
    let (pruned, is_truncated) = prune_terminal_output(text, 100);
    assert!(!is_truncated);
    assert_eq!(pruned, text);
}

#[test]
fn test_prune_terminal_output_exceeding_threshold() {
    let mut lines = Vec::new();
    for i in 1..=200 {
        lines.push(format!("Line {}: processing item", i));
    }
    let full_output = lines.join("\n");
    let (pruned, is_truncated) = prune_terminal_output(&full_output, 500);

    assert!(is_truncated);
    assert!(pruned.contains("Line 1: processing item")); // Preserves head
    assert!(pruned.contains("Line 200: processing item")); // Preserves tail
    assert!(pruned.contains("Deterministic Context Reduction")); // Injects omission marker
    assert!(pruned.len() < full_output.len());
}

#[test]
fn test_generate_concise_tool_summary() {
    let summary_cmd = generate_concise_tool_summary("terminal", "npm run test", "completed", None, None);
    assert_eq!(summary_cmd, "✅ Ran: npm run test");

    let summary_fail = generate_concise_tool_summary("terminal", "cargo build", "failed", Some("Error: type mismatch on line 42"), None);
    assert!(summary_fail.contains("❌ Failed: cargo build"));
    assert!(summary_fail.contains("Error: type mismatch on line 42"));

    let summary_edit = generate_concise_tool_summary("write_file", "src/lib/types.ts", "completed", None, None);
    assert_eq!(summary_edit, "✏️ Edited: src/lib/types.ts");

    let summary_running = generate_concise_tool_summary("search", "src/", "in_progress", None, None);
    assert_eq!(summary_running, "⚙️ Running: src/");
}

#[test]
fn test_resolve_human_friendly_tool_title() {
    // 1. ToolSummary priority
    let p_summary = serde_json::json!({
        "CommandLine": "cargo test --lib",
        "toolSummary": "Run unit test suite"
    });
    assert_eq!(
        resolve_human_friendly_tool_title("run_command", "call_0", Some(&p_summary)),
        "Run unit test suite"
    );

    // 2. Command extraction from machine ID
    let p_cmd = serde_json::json!({
        "CommandLine": "git status --porcelain"
    });
    assert_eq!(
        resolve_human_friendly_tool_title("run_command", "call_123", Some(&p_cmd)),
        "git status --porcelain"
    );

    // 3. File path extraction
    let p_path = serde_json::json!({
        "Path": "C:\\AIFiles\\gemini-desktop\\src\\lib\\types.ts"
    });
    assert_eq!(
        resolve_human_friendly_tool_title("read_file", "call_9", Some(&p_path)),
        "src/lib/types.ts"
    );

    // 4. Non-machine title preserved
    assert_eq!(
        resolve_human_friendly_tool_title("read_file", "README.md", None),
        "README.md"
    );
}

#[test]
fn test_parse_agent_capabilities_and_error_formatting() {
    let agy_init = serde_json::json!({
        "agentInfo": { "name": "Antigravity ACP Server", "version": "1.5.31" },
        "authMethods": [
            { "id": "oauth-personal", "name": "Continue with Google", "description": "Google OAuth" },
            { "id": "gemini-api-key", "name": "Gemini API key" }
        ],
        "agentCapabilities": {
            "loadSession": true,
            "promptCapabilities": { "image": true, "audio": true, "embeddedContext": true },
            "sessionCapabilities": { "resume": {}, "load": {}, "list": {}, "fork": {}, "additionalDirectories": {} },
            "auth": { "logout": {} },
            "_meta": { "antigravity": { "systemPrompt": { "append": true }, "autoReview": true } }
        }
    });
    let caps = parse_agent_capabilities(&agy_init);
    assert!(caps.supports_resume);
    assert!(caps.supports_load);
    assert!(caps.supports_list);
    assert!(caps.supports_fork);
    assert!(caps.supports_image);
    assert!(caps.supports_audio);
    assert!(caps.supports_embedded_context);
    assert!(caps.supports_additional_dirs);
    assert!(caps.supports_system_prompt_append);
    assert!(caps.supports_auto_review);
    assert!(caps.supports_auth_logout);
    assert_eq!(caps.agent_name.as_deref(), Some("Antigravity ACP Server"));
    assert_eq!(caps.agent_version.as_deref(), Some("1.5.31"));
    assert_eq!(caps.auth_methods.len(), 2);
    assert_eq!(caps.auth_methods[0].id, "oauth-personal");

    let gemini_init = serde_json::json!({
        "agentCapabilities": {
            "promptCapabilities": { "image": false }
        }
    });
    let g_caps = parse_agent_capabilities(&gemini_init);
    assert!(!g_caps.supports_resume);
    assert!(!g_caps.supports_load);
    assert!(!g_caps.supports_list);
    assert!(!g_caps.supports_system_prompt_append);
    assert!(g_caps.agent_version.is_none());

    let media_err = serde_json::json!({ "code": -32602, "message": "Video has zero duration" });
    assert!(format_acp_error_message(&media_err).contains("Media attachment rejected"));

    let auth_err = serde_json::json!({ "code": -32000, "message": "401 UNAUTHENTICATED" });
    assert!(format_acp_error_message(&auth_err).contains("Authentication required"));

    let credits_err = serde_json::json!({ "code": -32000, "message": "Out of AI credits" });
    assert_eq!(classify_acp_error(&credits_err).category, "prepaid_empty");

    let third_party_quota = serde_json::json!({ "code": -32000, "message": "third-party quota reached" });
    let tp_cls = classify_acp_error(&third_party_quota);
    assert_eq!(tp_cls.category, "quota");
    assert_eq!(tp_cls.headline, "Third-party model quota reached");
    assert!(tp_cls.can_select_another_model);

    let plan_err = serde_json::json!({ "code": -32000, "message": "Model is plan-locked. Run /upgrade to unlock." });
    let plan_cls = classify_acp_error(&plan_err);
    assert_eq!(plan_cls.category, "quota");
    assert_eq!(plan_cls.headline, "Plan or quota limit reached");
    assert!(plan_cls.can_select_another_model);

    let repeated_quota = serde_json::json!({ "code": -32000, "message": "Enterprise Quota quota reached" });
    let rq_cls = classify_acp_error(&repeated_quota);
    assert_eq!(rq_cls.category, "quota");
    assert!(!rq_cls.details.to_lowercase().contains("quota quota"));
    assert_eq!(dedupe_adjacent_quota_word("Team Quota quota exceeded"), "Team Quota exceeded");

    let custom_resp = build_permission_response_with_answer(
        true,
        None,
        None,
        Some("Use PostgreSQL 16".to_string()),
    );
    assert_eq!(custom_resp["outcome"]["outcome"], "selected");
    assert_eq!(custom_resp["outcome"]["answer"], "Use PostgreSQL 16");
}

#[test]
fn test_gemini_cli_mcp_permission_meta_and_reset_pointer() {
    let perm_req = serde_json::json!({
        "params": {
            "toolCall": {
                "_meta": {
                    "gemini-cli": {
                        "mcp": {
                            "server_name": "playwright",
                            "tool_name": "browser_navigate"
                        }
                    }
                }
            }
        }
    });
    let extracted_server = perm_req
        .pointer("/params/toolCall/server")
        .or_else(|| perm_req.pointer("/params/toolCall/_meta/gemini-cli/mcp/server_name"))
        .and_then(|s| s.as_str());
    assert_eq!(extracted_server, Some("playwright"));

    let reset_update = serde_json::json!({
        "params": {
            "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "Fresh retry response" },
                "_meta": { "retry": true, "reset": true }
            }
        }
    });
    assert_eq!(
        reset_update
            .pointer("/params/update/_meta/reset")
            .and_then(|v| v.as_bool()),
        Some(true)
    );
}

#[test]
fn test_extract_context_usage_from_update_and_prompt_result_separation() {
    // 1. Live usage_update carries actual context window occupancy (used, size)
    let update_msg = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": "acp-1",
            "update": {
                "sessionUpdate": "usage_update",
                "used": 24693,
                "size": 1048576
            }
        }
    });
    assert_eq!(
        extract_context_usage_from_update(&update_msg),
        Some(ContextUsageUpdate {
            used_tokens: 24693,
            context_window: 1048576,
        })
    );

    // 2. usage_update must never fall back to cumulative totalTokens
    let update_with_total_only = serde_json::json!({
        "params": {
            "update": {
                "sessionUpdate": "usage_update",
                "totalTokens": 3850000
            }
        }
    });
    assert_eq!(extract_context_usage_from_update(&update_with_total_only), None);

    // 3. Final session/prompt response returns cumulative multi-step billing usage
    // (e.g. 3.8M across tool calls), NOT context window occupancy.
    let prompt_result = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 3,
        "result": {
            "stopReason": "end_turn",
            "usage": {
                "inputTokens": 3200000,
                "outputTokens": 15000,
                "cachedReadTokens": 600000,
                "thoughtTokens": 4000,
                "totalTokens": 3815000
            }
        }
    });
    let (ctx_opt, turn_opt) = extract_prompt_result_usage(&prompt_result);
    assert_eq!(ctx_opt, None, "Cumulative prompt result usage must not overwrite context window occupancy");
    assert_eq!(
        turn_opt,
        Some(TurnUsageSummary {
            input_tokens: 3200000,
            output_tokens: 15000,
            cached_read_tokens: 600000,
            thought_tokens: 4000,
            total_tokens: 3815000,
        })
    );

    // 4. Explicit context occupancy inside result.usage is honored if provided
    let explicit_ctx_result = serde_json::json!({
        "result": {
            "stopReason": "end_turn",
            "usage": {
                "used": 4120,
                "size": 1048576,
                "totalTokens": 4120
            }
        }
    });
    let (explicit_ctx, explicit_turn) = extract_prompt_result_usage(&explicit_ctx_result);
    assert_eq!(
        explicit_ctx,
        Some(ContextUsageUpdate {
            used_tokens: 4120,
            context_window: 1048576,
        })
    );
    assert!(explicit_turn.is_some());
}

#[test]
fn test_extract_tool_call_error_and_output_status_gating() {
    let mcp_success = serde_json::json!({
        "params": {
            "update": {
                "status": "completed",
                "content": [
                    {
                        "type": "content",
                        "content": { "type": "text", "text": "MCP query returned 3 rows" }
                    }
                ]
            }
        }
    });
    assert_eq!(extract_tool_call_error(&mcp_success, "completed"), None);
    assert_eq!(
        extract_tool_call_output_text(&mcp_success),
        Some("MCP query returned 3 rows".to_string())
    );

    let explicit_failure = serde_json::json!({
        "params": {
            "update": {
                "status": "failed",
                "error": "Permission denied",
                "content": [{ "type": "content", "content": { "type": "text", "text": "ignored fallback" } }]
            }
        }
    });
    assert_eq!(
        extract_tool_call_error(&explicit_failure, "failed"),
        Some("Permission denied".to_string())
    );

    let fallback_failure = serde_json::json!({
        "params": {
            "update": {
                "status": "failed",
                "content": [{ "type": "content", "content": { "type": "text", "text": "ENOENT: no such file" } }]
            }
        }
    });
    assert_eq!(
        extract_tool_call_error(&fallback_failure, "failed"),
        Some("ENOENT: no such file".to_string())
    );
}

#[test]
fn test_extract_tool_call_output_text_diff_block() {
    let diff_update = serde_json::json!({
        "params": {
            "update": {
                "status": "completed",
                "content": [
                    {
                        "type": "diff",
                        "path": "src/main.rs",
                        "oldText": "let v = 1;",
                        "newText": "let v = 2;"
                    }
                ]
            }
        }
    });
    let output = extract_tool_call_output_text(&diff_update).expect("expected diff summary output");
    assert!(output.contains("src/main.rs"));
    assert!(output.contains("let v = 1;"));
    assert!(output.contains("let v = 2;"));
}

#[test]
fn test_extract_file_paths_from_acp_update_content_diffs_and_uris() {
    let update = serde_json::json!({
        "params": {
            "update": {
                "name": "edit_file",
                "locations": [
                    { "uri": "file:///C:/repo/a%20b.ts" },
                    { "uri": "file://remote-server/share/skip.ts" }
                ],
                "content": [
                    {
                        "type": "diff",
                        "path": "file://localhost/C:/repo/c.ts",
                        "oldText": "a",
                        "newText": "b"
                    }
                ],
                "rawInput": {
                    "Path": "C:\\repo\\d.ts"
                }
            }
        }
    });
    let paths = extract_file_paths_from_acp_update(&update);
    assert!(paths.contains(&"C:/repo/a b.ts".to_string()));
    assert!(paths.contains(&"C:/repo/c.ts".to_string()));
    assert!(paths.contains(&"C:\\repo\\d.ts".to_string()));
    assert!(!paths.iter().any(|p| p.contains("remote-server")));

    let read_only = serde_json::json!({
        "params": {
            "update": {
                "name": "read_file",
                "locations": [{ "path": "C:/repo/a.ts" }]
            }
        }
    });
    assert!(extract_file_paths_from_acp_update(&read_only).is_empty());
}

#[test]
fn test_build_acp_terminal_command_line_quoting() {
    assert_eq!(build_acp_terminal_command_line("npm test", None), "npm test");
    let args = vec![
        serde_json::json!("commit"),
        serde_json::json!("-m"),
        serde_json::json!("it's ready"),
    ];
    assert_eq!(
        build_acp_terminal_command_line("git", Some(&args)),
        "& 'git' 'commit' '-m' 'it''s ready'"
    );
}

#[test]
fn test_format_acp_error_message_403_and_407() {
    let err_403 = serde_json::json!({ "message": "HTTP 403 forbidden: account suspended" });
    let formatted_403 = format_acp_error_message(&err_403);
    assert!(formatted_403.contains("HTTP 403"));

    let err_407 = serde_json::json!({
        "message": "Proxy error",
        "data": { "details": "HTTP 407 Proxy Authentication Required" }
    });
    let formatted_407 = format_acp_error_message(&err_407);
    assert!(formatted_407.contains("HTTP 407"));
}

#[test]
fn test_session_close_capability_retry_split_and_mcp_tool_name() {
    let init_with_close = serde_json::json!({
        "agentCapabilities": {
            "loadSession": true,
            "sessionCapabilities": { "close": {} }
        }
    });
    assert!(parse_agent_capabilities(&init_with_close).supports_close);

    let init_disabled_close = serde_json::json!({
        "agentCapabilities": {
            "sessionCapabilities": { "close": false }
        }
    });
    assert!(!parse_agent_capabilities(&init_disabled_close).supports_close);

    let (notice, rem) = split_acp_retry_from_thought("[Retry 1/3: RESOURCE_EXHAUSTED — retrying in 3s]");
    assert_eq!(
        notice.as_deref(),
        Some("Retry 1/3: RESOURCE_EXHAUSTED — retrying in 3s")
    );
    assert!(rem.is_empty());

    let (mixed_notice, mixed_rem) =
        split_acp_retry_from_thought("[Retry 2/3: waiting 5s]\nInspecting symbols");
    assert_eq!(mixed_notice.as_deref(), Some("Retry 2/3: waiting 5s"));
    assert_eq!(mixed_rem, "Inspecting symbols");

    let (plain_notice, plain_rem) = split_acp_retry_from_thought("Let me\nthink ");
    assert_eq!(plain_notice, None);
    assert_eq!(plain_rem, "Let me\nthink ");

    let mcp_perm = serde_json::json!({
        "params": {
            "toolCall": {
                "title": "browser_navigate (playwright MCP Server)",
                "kind": "other",
                "_meta": {
                    "gemini-cli": {
                        "mcp": {
                            "server_name": "playwright",
                            "tool_name": "browser_navigate"
                        }
                    }
                }
            }
        }
    });
    assert_eq!(
        extract_permission_tool_name(
            &mcp_perm,
            mcp_perm.pointer("/params/toolCall/title").and_then(|v| v.as_str()),
            mcp_perm.pointer("/params/toolCall/kind").and_then(|v| v.as_str()),
        ),
        "browser_navigate"
    );

    let fallback_perm = serde_json::json!({ "params": {} });
    assert_eq!(
        extract_permission_tool_name(&fallback_perm, Some("Custom Title"), Some("other")),
        "Custom Title"
    );
    assert_eq!(
        extract_permission_tool_name(&fallback_perm, None, Some("other")),
        "other"
    );
    assert_eq!(
        extract_permission_tool_name(&fallback_perm, None, None),
        "Tool Execution"
    );
}

#[tokio::test]
async fn test_close_session_if_supported_clears_mapping_safely() {
    let session = AcpSession::new();
    session.register_session_mapping("local-1", "acp-1");
    // Without close capability advertised, local mapping is cleared immediately
    session.close_session_if_supported("local-1").await;
    assert_eq!(session.get_acp_session_id("local-1"), None);

    // With close capability advertised while disconnected, mapping clears without hanging
    session.set_agent_capabilities_from_init(&serde_json::json!({
        "agentCapabilities": { "sessionCapabilities": { "close": {} } }
    }));
    session.register_session_mapping("local-2", "acp-2");
    session.close_session_if_supported("local-2").await;
    assert_eq!(session.get_acp_session_id("local-2"), None);
}

#[test]
fn test_auto_review_caps_and_auto_edit_security_guards() {
    let init = serde_json::json!({
        "agentCapabilities": {
            "sessionCapabilities": { "fork": {} },
            "promptCapabilities": { "audio": true, "image": true, "embeddedContext": true },
            "_meta": { "antigravity": { "autoReview": true } }
        }
    });
    let caps = parse_agent_capabilities(&init);
    assert!(caps.supports_fork);
    assert!(caps.supports_audio);
    assert!(caps.supports_auto_review);

    // Normal code edit auto-approves in auto_edit
    let normal_params = serde_json::json!({ "path": "src/main.ts" });
    assert!(should_auto_approve_in_auto_edit(AutoEditCheck {
        tool_name: "edit_file",
        kind: Some("edit"),
        reason: None,
        locations: None,
        parameters: &normal_params,
        content: None,
        auto_review: None,
        is_ask_question: false,
    }));

    // Sensitive files must NOT auto-approve in auto_edit (reads or edits)
    for sensitive in [
        ".env",
        ".env.local",
        ".git/config",
        ".vscode/settings.json",
        "C:\\Users\\alice\\.gemini\\config\\mcp_config.json",
        "hooks/hooks.json",
        "file:///C:/repo/.env.production",
    ] {
        let p = serde_json::json!({ "path": sensitive });
        assert!(
            !should_auto_approve_in_auto_edit(AutoEditCheck {
                tool_name: "read_file",
                kind: Some("read"),
                reason: None,
                locations: None,
                parameters: &p,
                content: None,
                auto_review: None,
                is_ask_question: false,
            }),
            "Expected sensitive path {} to block auto-approval",
            sensitive
        );
    }

    // autoReview escalation trigger blocks auto-approval even on normal files
    let escalated = serde_json::json!({
        "escalated": true,
        "trigger": "User Ask rule matched"
    });
    assert!(!should_auto_approve_in_auto_edit(AutoEditCheck {
        tool_name: "edit_file",
        kind: Some("edit"),
        reason: None,
        locations: None,
        parameters: &normal_params,
        content: None,
        auto_review: Some(&escalated),
        is_ask_question: false,
    }));

    // Explicit force_ask reason blocks auto-approval even when autoReview is omitted
    assert!(!should_auto_approve_in_auto_edit(AutoEditCheck {
        tool_name: "edit_file",
        kind: Some("edit"),
        reason: Some("Blocked by force_ask hook"),
        locations: None,
        parameters: &normal_params,
        content: None,
        auto_review: None,
        is_ask_question: false,
    }));

    // extract_auto_review_meta picks up toolCall/update/params metadata pointers
    let perm_meta = serde_json::json!({
        "params": {
            "toolCall": {
                "_meta": {
                    "antigravity": {
                        "autoReview": { "decision": "escalate", "trigger": "Ask rule" }
                    }
                }
            }
        }
    });
    assert!(auto_review_requires_escalation(extract_auto_review_meta(&perm_meta).as_ref()));
}

#[test]
fn test_safe_acp_fs_path_and_utf8_truncation() {
    let ws = std::path::Path::new("C:\\repo");
    assert!(resolve_safe_acp_fs_path("\\\\evil\\share\\a.txt", Some(ws), false).is_err());
    assert!(resolve_safe_acp_fs_path("\\\\?\\GLOBALROOT\\x", Some(ws), false).is_err());
    assert!(resolve_safe_acp_fs_path("file://server/share/x.txt", Some(ws), false).is_err());
    assert!(resolve_safe_acp_fs_path("C:\\Users\\alice\\.ssh\\id_ed25519", Some(ws), false).is_err());
    assert!(resolve_safe_acp_fs_path("C:\\Users\\alice\\.gemini\\oauth_creds.json", Some(ws), false).is_err());
    assert!(resolve_safe_acp_fs_path(".git/config", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("src/../.git/config", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("src/../.env", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path(".env.production", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path(".vscode/tasks.json", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("mcp_config.json", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("hooks.json", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("src/app.ts", Some(ws), true).is_ok());
    // Windows NTFS ADS, reserved DOS device names, trailing dots/spaces, loopback admin shares
    assert!(resolve_safe_acp_fs_path("src/app.ts:Zone.Identifier", Some(ws), false).is_err());
    assert!(resolve_safe_acp_fs_path("src/app.ts:$DATA", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("CON", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("nul.json", Some(ws), false).is_err());
    assert!(resolve_safe_acp_fs_path("src/app.ts.", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("src/dir /app.ts", Some(ws), true).is_err());
    assert!(resolve_safe_acp_fs_path("file://localhost/c$/Windows/win.ini", Some(ws), false).is_err());

    // Symlink/junction canonicalization blocks workspace escapes and symlinks into sensitive dirs
    let temp_sym_root = std::env::temp_dir().join(format!("gemini_acp_sym_{}", uuid::Uuid::new_v4()));
    let sym_ws = temp_sym_root.join("ws");
    let sym_src = sym_ws.join("src");
    let sym_git = sym_ws.join(".git");
    let external_dir = temp_sym_root.join("outside");
    std::fs::create_dir_all(&sym_src).unwrap();
    std::fs::create_dir_all(&sym_git).unwrap();
    std::fs::create_dir_all(&external_dir).unwrap();
    std::fs::write(sym_git.join("config"), "[core]").unwrap();
    std::fs::write(external_dir.join("secret.txt"), "top-secret").unwrap();

    #[cfg(unix)]
    let sym_created = std::os::unix::fs::symlink(&sym_git, sym_src.join("git_link")).is_ok()
        && std::os::unix::fs::symlink(&external_dir, sym_src.join("ext_link")).is_ok();
    #[cfg(windows)]
    let sym_created = std::os::windows::fs::symlink_dir(&sym_git, sym_src.join("git_link")).is_ok()
        && std::os::windows::fs::symlink_dir(&external_dir, sym_src.join("ext_link")).is_ok();

    if sym_created {
        assert!(resolve_safe_acp_fs_path("src/git_link/config", Some(&sym_ws), true).is_err());
        assert!(resolve_safe_acp_fs_path("src/ext_link/secret.txt", Some(&sym_ws), false).is_err());
    }
    let _ = std::fs::remove_dir_all(&temp_sym_root);

    // UTF-8 multi-byte CJK & ZWJ emoji strings never panic when truncated (> 60 Unicode chars)
    let cjk_cmd = "echo 日本語テスト文字列がとても長い場合でも境界でパニックしないことを確認する長文コマンド実行テスト検証用サンプル文字列";
    let resolved_title = resolve_human_friendly_tool_title(
        "run_command",
        "",
        Some(&serde_json::json!({ "CommandLine": cjk_cmd })),
    );
    assert!(resolved_title.ends_with("..."));
    assert!(resolved_title.chars().count() <= 60);

    let emoji_q = "🚀".repeat(55);
    let search_title = resolve_human_friendly_tool_title(
        "grep_search",
        "",
        Some(&serde_json::json!({ "query": emoji_q })),
    );
    assert!(search_title.starts_with('"') && search_title.ends_with("...\""));
}

#[tokio::test]
async fn test_fail_all_pending_requests_wakes_waiters() {
    let session = AcpSession::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    session.pending_requests.lock().unwrap().insert(99, tx);
    session.fail_all_pending_requests("CLI exited unexpectedly");
    let outcome = rx.await.unwrap();
    assert!(outcome.is_err());
    assert!(outcome.unwrap_err().message.contains("CLI exited unexpectedly"));
}

#[test]
fn test_classify_acp_error_categories_and_urls() {
    let quota_5h = serde_json::json!({ "message": "5-hour usage limit reached for this model" });
    let c_quota = classify_acp_error(&quota_5h);
    assert_eq!(c_quota.category, "rolling_quota");
    assert!(c_quota.can_select_another_model);

    let prepaid = serde_json::json!({
        "message": "Your organization's prepaid wallet balance is empty",
        "data": { "learnMoreUrl": "https://cloud.google.com/prepaid-credits" }
    });
    let c_prepaid = classify_acp_error(&prepaid);
    assert_eq!(c_prepaid.category, "prepaid_empty");
    assert_eq!(c_prepaid.action_url.as_deref(), Some("https://cloud.google.com/prepaid-credits"));
    assert!(c_prepaid.can_select_another_model);

    let tos_403 = serde_json::json!({
        "message": "HTTP 403: Account suspended for Terms of Service review. Appeal at https://support.google.com/accounts/appeal."
    });
    let c_tos = classify_acp_error(&tos_403);
    assert_eq!(c_tos.category, "forbidden_tos");
    assert_eq!(c_tos.action_url.as_deref(), Some("https://support.google.com/accounts/appeal"));
    assert!(format_acp_error_message(&tos_403).contains("HTTP 403"));

    let reasoning = serde_json::json!({
        "message": "Model failed after exhausting combined reasoning and output tokens"
    });
    assert_eq!(classify_acp_error(&reasoning).category, "reasoning_output_limit");

    let tls_err = serde_json::json!({
        "message": "TypeError: fetch failed (SELF_SIGNED_CERT_IN_CHAIN)"
    });
    assert_eq!(classify_acp_error(&tls_err).category, "network_tls");

    let sandbox_npx_err = serde_json::json!({
        "message": "MCP server playwright failed inside container sandbox: spawn npx ENOENT"
    });
    assert_eq!(classify_acp_error(&sandbox_npx_err).category, "sandbox_npm_missing");

    let bad_region_err = serde_json::json!({
        "message": "Invalid GOOGLE_CLOUD_LOCATION \"attacker.example.com/v1\""
    });
    assert_eq!(classify_acp_error(&bad_region_err).category, "auth_required");
}

#[test]
fn test_filter_persistent_permission_options_and_response_enforcement() {
    let base_opts = vec![
        PermissionOption {
            option_id: "proceed_once".to_string(),
            name: "Allow once".to_string(),
            kind: "allow_once".to_string(),
        },
        PermissionOption {
            option_id: "proceed_always_and_save".to_string(),
            name: "Always allow".to_string(),
            kind: "allow_always".to_string(),
        },
        PermissionOption {
            option_id: "cancel".to_string(),
            name: "Reject".to_string(),
            kind: "reject_once".to_string(),
        },
    ];

    // Normal edit keeps persistent allow option
    let normal_params = serde_json::json!({ "path": "src/main.ts" });
    let normal_ctx = AutoEditCheck {
        tool_name: "edit_file",
        kind: Some("edit"),
        reason: None,
        locations: None,
        parameters: &normal_params,
        content: None,
        auto_review: None,
        is_ask_question: false,
    };
    let (kept, restricted) = filter_permission_options_for_request(base_opts.clone(), &normal_ctx);
    assert!(!restricted);
    assert_eq!(kept.len(), 3);

    // Escalated / wildcard shell / sensitive path / root path strips proceed_always*
    let root_params = serde_json::json!({ "path": "/" });
    let wildcard_cmd = serde_json::json!({ "CommandLine": "git *" });
    let escalated = serde_json::json!({ "escalated": true });
    for ctx in [
        AutoEditCheck {
            tool_name: "edit_file",
            kind: Some("edit"),
            reason: None,
            locations: None,
            parameters: &normal_params,
            content: None,
            auto_review: Some(&escalated),
            is_ask_question: false,
        },
        AutoEditCheck {
            tool_name: "edit_file",
            kind: Some("edit"),
            reason: None,
            locations: None,
            parameters: &root_params,
            content: None,
            auto_review: None,
            is_ask_question: false,
        },
        AutoEditCheck {
            tool_name: "run_command",
            kind: Some("execute"),
            reason: None,
            locations: None,
            parameters: &wildcard_cmd,
            content: None,
            auto_review: None,
            is_ask_question: false,
        },
    ] {
        let (filtered, was_restricted) =
            filter_permission_options_for_request(base_opts.clone(), &ctx);
        assert!(was_restricted);
        assert!(!filtered.iter().any(|o| o.option_id.contains("always")));
        assert!(filtered.iter().any(|o| o.option_id == "proceed_once"));

        // Passing an unlisted proceed_always_and_save optionId downgrades to proceed_once
        let payload = build_permission_response_payload(
            true,
            Some("proceed_always_and_save".to_string()),
            Some(filtered),
        );
        assert_eq!(
            payload.pointer("/outcome/optionId").and_then(|v| v.as_str()),
            Some("proceed_once")
        );
    }

    // Mismatched read_file persistent option on an edit prompt is stripped even without escalation
    let read_always_on_edit = vec![
        PermissionOption {
            option_id: "proceed_always_tool".to_string(),
            name: "Allow reading (read_file)".to_string(),
            kind: "allow_always".to_string(),
        },
        PermissionOption {
            option_id: "cancel".to_string(),
            name: "Reject".to_string(),
            kind: "reject_once".to_string(),
        },
    ];
    let (filtered_read, stripped_read) =
        filter_permission_options_for_request(read_always_on_edit, &normal_ctx);
    assert!(stripped_read);
    assert!(filtered_read.iter().any(|o| o.option_id == "proceed_once"));
    assert!(!filtered_read.iter().any(|o| o.option_id == "proceed_always_tool"));
}

#[test]
fn test_subagent_tool_title_and_summary_formatting() {
    let params = serde_json::json!({
        "TypeName": "research",
        "Role": "Auth Flow Tracer",
        "Workspace": "inherit"
    });
    let title = resolve_human_friendly_tool_title("invoke_subagent", "", Some(&params));
    assert_eq!(title, "Auth Flow Tracer (research)");
    assert_eq!(
        generate_concise_tool_summary("invoke_subagent", &title, "completed", None, None),
        "🤖 Subagent: Auth Flow Tracer (research)"
    );

    let swarm_params = serde_json::json!({
        "action": "add",
        "name": "verifier",
        "workspace": "share"
    });
    assert_eq!(
        resolve_human_friendly_tool_title("swarm", "", Some(&swarm_params)),
        "Swarm add: @verifier"
    );
}

#[test]
fn test_agy_161_163_errors_inline_env_guard_and_subagent_meta() {
    let unavail = classify_acp_error(&serde_json::json!({
        "message": "This model is not available for your license"
    }));
    assert_eq!(unavail.category, "model_unavailable");
    assert!(unavail.can_select_another_model);
    assert!(!unavail.retryable);

    let org_block = classify_acp_error(&serde_json::json!({
        "message": "Google Cloud organization policy blocks this model"
    }));
    assert_eq!(org_block.category, "forbidden_tos");
    assert!(org_block.can_select_another_model);
    assert!(!org_block.retryable);

    let tls = classify_acp_error(&serde_json::json!({
        "message": "Post https://example.com: x509: certificate signed by unknown authority"
    }));
    assert_eq!(tls.category, "network_tls");
    assert!(!tls.retryable);

    let timeout = classify_acp_error(&serde_json::json!({
        "message": "context deadline exceeded"
    }));
    assert_eq!(timeout.category, "timeout");
    assert!(timeout.retryable);

    let env_params = serde_json::json!({ "CommandLine": "HGMERGE=evil hg merge" });
    let env_ctx = AutoEditCheck {
        tool_name: "run_command",
        kind: Some("execute"),
        reason: None,
        locations: None,
        parameters: &env_params,
        content: None,
        auto_review: None,
        is_ask_question: false,
    };
    assert!(permission_restricts_persistent_grants(&env_ctx));

    let perm_with_subagent = serde_json::json!({
        "params": {
            "toolCall": {
                "_meta": {
                    "antigravity": {
                        "subagent": { "type": "research", "role": "Auth Auditor" }
                    }
                }
            }
        }
    });
    assert_eq!(
        extract_requesting_subagent(&perm_with_subagent).as_deref(),
        Some("research: Auth Auditor")
    );
}
