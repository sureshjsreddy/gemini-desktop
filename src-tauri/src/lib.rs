mod process_manager;
mod acp_client;
mod database;
mod engines;
mod transports;
mod commands;

use commands::*;
use database::DbManager;
use process_manager::ProcessSupervisor;
use acp_client::AcpSession;
use std::sync::Arc;
use tokio::sync::Mutex;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db = DbManager::new().expect("Failed to initialize SQLite database");
    let supervisor = ProcessSupervisor::new();
    let acp_session = Arc::new(AcpSession::new());
    let active_process_workspace = Arc::new(Mutex::new(None));
    let active_child = Arc::new(Mutex::new(None));
    let search_generation = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let state = AppState {
        db,
        supervisor,
        acp_session,
        active_process_workspace,
        active_child,
        search_generation,
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(state)
        .setup(|app| {
            commands::ensure_windows_aumid();
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                commands::register_global_debug_hotkey(handle);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            check_gemini_env,
            get_workspaces,
            save_workspace,
            delete_workspace,
            get_sessions,
            create_session,
            rename_session,
            fork_session,
            delete_session,
            get_session_messages,
            save_message,
            send_prompt,
            cancel_prompt,
            steer_prompt,
            rewind_turn,
            respond_tool_permission,
            get_prompts,
            search_history,
            export_session,
            list_workspace_files,
            read_workspace_dir,
            search_workspace_files,
            cancel_workspace_search,
            open_workspace_file,
            check_directory_exists,
            validate_workspace_path,
            create_workspace_directory,
            probe_workspace_context,
            check_gemini_sandbox_npm_readiness,
            write_gemini_sandbox_dockerfile,
            pick_workspace_directory,
            get_default_workspace_dir,
            save_clipboard_image,
            get_mcp_config,
            save_mcp_config,
            get_session_mcp_servers,
            diagnose_mcp_runtime,
            detect_importable_gemini_mcp,
            import_mcp_from_gemini,
            import_gemini_plugins_via_agy,
            import_claude_plugins_via_agy,
            validate_agy_plugin,
            sync_workspace_skills_for_agy,
            run_terminal_command,
            restart_gemini_session,
            set_active_session_model,
            check_app_update,
            launch_winget_upgrade,
            get_app_version,
            get_gemini_auth_config,
            save_gemini_auth_config,
            get_user_env_vars_status,
            sync_user_env_vars,
            launch_gemini_login,
            pick_credentials_file,
            install_gemini_cli,
            detect_gcloud_status,
            test_gemini_cli,
            discover_gemini_models,
            read_file_snippet,
            get_clipboard_text,
            show_toast_notification,
            focus_app_window,
            get_session_file_changes,
            revert_session_file,
            revert_all_session_files,
            clear_session_snapshots,
            get_global_cli_settings,
            save_global_cli_settings,
            get_gemini_runtime_insights,
            get_active_cli_engine,
            set_active_cli_engine,
            get_cli_engines_status,
            get_engines_catalog,
            test_agy_cli,
            launch_agy_login,
            get_agy_login_status,
            logout_agy,
            get_acp_runtime_info,
            update_or_install_agy_cli,
            check_cli_path_status,
            add_cli_to_user_path,
            create_continuation_session,
            git_get_status,
            git_trust_repository,
            git_init_repo,
            git_stage_file,
            git_unstage_file,
            git_stage_all,
            git_unstage_all,
            git_undo_change,
            git_undo_all,
            git_commit,
            git_pull,
            git_push,
            git_get_file_diff,
            git_generate_commit_message,
            list_agy_plugins,
            list_gemini_extensions,
            toggle_agy_plugin,
            install_agy_plugin,
            uninstall_agy_plugin,
            create_custom_plugin,
            open_plugin_directory,
            get_akbo_pool_config,
            save_akbo_pool_config,
            get_akbo_cli_status,
            install_akbo_cli_local,
            get_agy_usage,
            list_agy_conversations,
            compact_agy_conversations,
            clean_agy_conversations,
            list_agy_agents,
            suggest_workspace_agents,
            list_power_tools_status,
            install_power_tool,
            uninstall_power_tool,
            scan_attachment_secrets,
            save_custom_agent_definition,
            delete_custom_agent_definition,
            open_agents_directory,
            list_context_rules,
            search_mention_sessions,
            git_preflight_guard,
            git_review_diff_with_ai,
            draft_workspace_instructions,
            write_workspace_agents_md,
            get_akbo_impacted_files,
            list_akbo_staged_proposals,
            resolve_akbo_staged_proposal,
            quick_explain_debug_error,
            summarize_session_changes,
            generate_workspace_skill,
            save_workspace_skill,
            search_workspace_code_content,
            run_ast_grep_scan,
            audit_workspace_dependencies,
            get_session_context_excerpt
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
