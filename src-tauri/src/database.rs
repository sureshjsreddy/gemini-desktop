use rusqlite::{params, Connection, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use uuid::Uuid;
use chrono::Utc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub path: String,
    pub model: String,
    pub system_prompt: Option<String>,
    pub approval_mode: Option<String>,
    pub track_file_changes: Option<bool>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub sandbox_enabled: Option<bool>,
    #[serde(default)]
    pub agent_name: Option<String>,
    #[serde(default)]
    pub additional_dirs: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub acp_engine: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub tool_calls_json: Option<String>,
    pub token_count: i64,
    #[serde(default)]
    pub acp_message_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptTemplate {
    pub id: String,
    pub title: String,
    pub category: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub message_id: String,
    pub session_id: String,
    pub session_title: String,
    pub role: String,
    pub snippet: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMentionMatch {
    pub session_id: String,
    pub workspace_id: String,
    pub title: String,
    pub snippet: String,
    pub updated_at: String,
}

pub struct DbManager {
    conn: Mutex<Connection>,
}

impl DbManager {
    pub fn new() -> Result<Self, String> {
        let app_dir = dirs_fallback().map_err(|e| e.to_string())?;
        fs::create_dir_all(&app_dir).map_err(|e| format!("Failed to create AppData directory: {}", e))?;

        let db_path = app_dir.join("gemini_desktop.db");
        let conn = Connection::open(&db_path).map_err(|e| format!("Failed to open SQLite database: {}", e))?;

        let manager = Self {
            conn: Mutex::new(conn),
        };

        manager.init_tables().map_err(|e| format!("DB Migration Error: {}", e))?;
        manager.seed_defaults().map_err(|e| format!("DB Seed Error: {}", e))?;

        Ok(manager)
    }

    fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.conn
            .lock()
            .map_err(|e| format!("Database mutex poisoned: {}", e))
    }

    fn ensure_column_exists(
        conn: &Connection,
        table: &str,
        column: &str,
        col_def: &str,
    ) -> Result<()> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", table))?;
        let exists = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .any(|name| name.eq_ignore_ascii_case(column));
        if !exists {
            conn.execute(
                &format!("ALTER TABLE {} ADD COLUMN {} {}", table, column, col_def),
                [],
            )?;
        }
        Ok(())
    }

    fn init_tables(&self) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;

        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;

        conn.execute_batch(
            "
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS workspaces (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                model TEXT NOT NULL DEFAULT 'auto',
                system_prompt TEXT,
                approval_mode TEXT DEFAULT 'default',
                track_file_changes INTEGER DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                workspace_id TEXT NOT NULL,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                tool_calls_json TEXT,
                token_count INTEGER DEFAULT 0,
                created_at TEXT NOT NULL,
                FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS prompts (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                category TEXT NOT NULL,
                content TEXT NOT NULL
            );

            -- Full Text Search Table
            CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                message_id UNINDEXED,
                session_id UNINDEXED,
                content
            );

            -- Triggers to maintain FTS index
            CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                INSERT INTO messages_fts(message_id, session_id, content)
                VALUES (new.id, new.session_id, new.content);
            END;

            CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                DELETE FROM messages_fts WHERE message_id = old.id;
            END;

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "
        )?;

        // Migration: add newer workspace & session columns only when absent, propagating genuine SQL errors
        Self::ensure_column_exists(&conn, "workspaces", "approval_mode", "TEXT DEFAULT 'default'")?;
        Self::ensure_column_exists(&conn, "workspaces", "track_file_changes", "INTEGER DEFAULT 0")?;
        Self::ensure_column_exists(&conn, "workspaces", "reasoning_effort", "TEXT")?;
        Self::ensure_column_exists(&conn, "workspaces", "sandbox_enabled", "INTEGER DEFAULT 0")?;
        Self::ensure_column_exists(&conn, "workspaces", "agent_name", "TEXT")?;
        Self::ensure_column_exists(&conn, "workspaces", "additional_dirs", "TEXT")?;

        // Migration: add ACP session binding columns to sessions table for native session/resume
        Self::ensure_column_exists(&conn, "sessions", "acp_session_id", "TEXT")?;
        Self::ensure_column_exists(&conn, "sessions", "acp_engine", "TEXT")?;
        // Migration: add upstream ACP turn/message identifier for per-turn session/fork
        Self::ensure_column_exists(&conn, "messages", "acp_message_id", "TEXT")?;

        // Performance indexes for workspace session listing and session message history
        conn.execute_batch(
            "
            CREATE INDEX IF NOT EXISTS idx_sessions_workspace_updated ON sessions(workspace_id, updated_at);
            CREATE INDEX IF NOT EXISTS idx_messages_session_created ON messages(session_id, created_at);
            ",
        )?;

        Ok(())
    }

    fn seed_defaults(&self) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;

        let count: i64 = conn.query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))?;
        if count == 0 {
            let now = Utc::now().to_rfc3339();
            let default_workspaces = vec![
                ("ws-personal", "Personal", "C:\\", "gemini-3.8-flash"),
            ];

            for (id, name, path, model) in default_workspaces {
                conn.execute(
                    "INSERT INTO workspaces (id, name, path, model, approval_mode, created_at) VALUES (?1, ?2, ?3, ?4, 'default', ?5)",
                    params![id, name, path, model, now],
                )?;
            }
        } else {
            // Remove legacy default workspaces if present
            let _ = conn.execute(
                "DELETE FROM workspaces WHERE id IN ('ws-kod2', 'ws-hr', 'ws-arch')",
                [],
            );
        }

        let prompt_count: i64 = conn.query_row("SELECT COUNT(*) FROM prompts", [], |r| r.get(0))?;
        if prompt_count == 0 {
            let default_prompts = vec![
                ("Analyze Architecture", "Architecture", "Analyze the architecture of the current workspace. Identify component boundaries, dependencies, potential bottlenecks, and single points of failure."),
                ("Generate Tests", "Testing", "Review the selected file or function and generate exhaustive unit tests covering edge cases, null inputs, and error scenarios."),
                ("Refactor Code", "Development", "Analyze this code for clarity, performance, and adherence to modern clean code standards. Propose an incremental refactor."),
                ("Generate Knowledge Base", "Documentation", "Summarize this module into a comprehensive markdown knowledge base entry including purpose, API contracts, and usage examples."),
                ("Review Design", "Design", "Critique this design or architectural pattern against SOLID and DRY principles. Recommend improvements."),
                ("Find Dead Code", "Maintenance", "Inspect this file/module and detect any unused methods, unreachable branches, dead variables, or obsolete dependencies."),
            ];

            for (title, cat, content) in default_prompts {
                let id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO prompts (id, title, category, content) VALUES (?1, ?2, ?3, ?4)",
                    params![id, title, cat, content],
                )?;
            }
        }

        Ok(())
    }

    pub fn list_workspaces(&self) -> Result<Vec<Workspace>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT id, name, path, model, system_prompt, approval_mode, track_file_changes, reasoning_effort, sandbox_enabled, agent_name, additional_dirs, created_at FROM workspaces ORDER BY name ASC")
            .map_err(|e| e.to_string())?;

        let rows = stmt.query_map([], |row| {
            let track_int: Option<i64> = row.get(6)?;
            let sandbox_int: Option<i64> = row.get(8)?;
            Ok(Workspace {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                model: row.get(3)?,
                system_prompt: row.get(4)?,
                approval_mode: row.get(5)?,
                track_file_changes: track_int.map(|v| v != 0),
                reasoning_effort: row.get(7)?,
                sandbox_enabled: sandbox_int.map(|v| v != 0),
                agent_name: row.get(9)?,
                additional_dirs: row.get(10)?,
                created_at: row.get(11)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn get_workspace(&self, id: &str) -> Result<Option<Workspace>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT id, name, path, model, system_prompt, approval_mode, track_file_changes, reasoning_effort, sandbox_enabled, agent_name, additional_dirs, created_at FROM workspaces WHERE id = ?1")
            .map_err(|e| e.to_string())?;

        let mut rows = stmt.query_map(params![id], |row| {
            let track_int: Option<i64> = row.get(6)?;
            let sandbox_int: Option<i64> = row.get(8)?;
            Ok(Workspace {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                model: row.get(3)?,
                system_prompt: row.get(4)?,
                approval_mode: row.get(5)?,
                track_file_changes: track_int.map(|v| v != 0),
                reasoning_effort: row.get(7)?,
                sandbox_enabled: sandbox_int.map(|v| v != 0),
                agent_name: row.get(9)?,
                additional_dirs: row.get(10)?,
                created_at: row.get(11)?,
            })
        }).map_err(|e| e.to_string())?;

        if let Some(r) = rows.next() {
            Ok(Some(r.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn save_workspace(&self, ws: Workspace) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO workspaces (id, name, path, model, system_prompt, approval_mode, track_file_changes, reasoning_effort, sandbox_enabled, agent_name, additional_dirs, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                path = excluded.path,
                model = excluded.model,
                system_prompt = excluded.system_prompt,
                approval_mode = excluded.approval_mode,
                track_file_changes = excluded.track_file_changes,
                reasoning_effort = excluded.reasoning_effort,
                sandbox_enabled = excluded.sandbox_enabled,
                agent_name = excluded.agent_name,
                additional_dirs = excluded.additional_dirs",
            params![
                ws.id,
                ws.name,
                ws.path,
                ws.model,
                ws.system_prompt,
                ws.approval_mode.as_deref().unwrap_or("default"),
                ws.track_file_changes.map(|b| if b { 1 } else { 0 }).unwrap_or(0),
                ws.reasoning_effort,
                ws.sandbox_enabled.map(|b| if b { 1 } else { 0 }).unwrap_or(0),
                ws.agent_name,
                ws.additional_dirs,
                ws.created_at
            ],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_workspace(&self, id: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM workspaces WHERE id = ?1", params![id]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_session(&self, session_id: &str) -> Result<Option<Session>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT id, workspace_id, title, acp_session_id, acp_engine, created_at, updated_at FROM sessions WHERE id = ?1")
            .map_err(|e| e.to_string())?;

        let mut rows = stmt.query_map(params![session_id], |row| {
            Ok(Session {
                id: row.get(0)?,
                workspace_id: row.get(1)?,
                title: row.get(2)?,
                acp_session_id: row.get(3)?,
                acp_engine: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        }).map_err(|e| e.to_string())?;

        if let Some(r) = rows.next() {
            Ok(Some(r.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn list_sessions(&self, workspace_id: &str) -> Result<Vec<Session>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT id, workspace_id, title, acp_session_id, acp_engine, created_at, updated_at FROM sessions WHERE workspace_id = ?1 ORDER BY updated_at DESC")
            .map_err(|e| e.to_string())?;

        let rows = stmt.query_map(params![workspace_id], |row| {
            Ok(Session {
                id: row.get(0)?,
                workspace_id: row.get(1)?,
                title: row.get(2)?,
                acp_session_id: row.get(3)?,
                acp_engine: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn create_session(&self, workspace_id: &str, title: &str) -> Result<Session, String> {
        let conn = self.lock_conn()?;
        let id = format!("session-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();

        conn.execute(
            "INSERT INTO sessions (id, workspace_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, workspace_id, title, now, now],
        ).map_err(|e| e.to_string())?;

        Ok(Session {
            id,
            workspace_id: workspace_id.to_string(),
            title: title.to_string(),
            acp_session_id: None,
            acp_engine: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn rename_session(&self, session_id: &str, title: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
            params![title, now, session_id],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Binds or clears the persisted ACP engine session identifier used for `session/resume`.
    pub fn update_session_acp_binding(
        &self,
        session_id: &str,
        acp_session_id: Option<&str>,
        acp_engine: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE sessions SET acp_session_id = ?1, acp_engine = ?2 WHERE id = ?3",
            params![acp_session_id, acp_engine, session_id],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn fork_session(
        &self,
        session_id: &str,
        up_to_message_id: Option<&str>,
        custom_title: Option<&str>,
    ) -> Result<Session, String> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;

        // 1. Get original session
        let (workspace_id, orig_title) = {
            let mut session_stmt = tx.prepare("SELECT workspace_id, title FROM sessions WHERE id = ?1")
                .map_err(|e| e.to_string())?;
            let orig: Option<(String, String)> = session_stmt.query_row(params![session_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            }).ok();
            orig.ok_or_else(|| "Original session not found".to_string())?
        };

        // 2. Load all messages for the session ordered by created_at
        let mut msgs_to_copy = Vec::new();
        let mut found_target = false;
        {
            let mut msg_stmt = tx.prepare(
                "SELECT id, role, content, tool_calls_json, token_count, acp_message_id, created_at FROM messages WHERE session_id = ?1 ORDER BY created_at ASC"
            ).map_err(|e| e.to_string())?;

            let rows = msg_stmt.query_map(params![session_id], |row| {
                Ok(Message {
                    id: row.get(0)?,
                    session_id: session_id.to_string(),
                    role: row.get(1)?,
                    content: row.get(2)?,
                    tool_calls_json: row.get(3)?,
                    token_count: row.get(4)?,
                    acp_message_id: row.get(5)?,
                    created_at: row.get(6)?,
                })
            }).map_err(|e| e.to_string())?;

            for r in rows {
                let m = r.map_err(|e| e.to_string())?;
                let is_target = up_to_message_id.map(|t| t == m.id).unwrap_or(false);
                msgs_to_copy.push(m);
                if is_target {
                    found_target = true;
                    break;
                }
            }
        }

        if let Some(target_id) = up_to_message_id {
            if !found_target {
                return Err(format!("Target message '{}' not found in session '{}'", target_id, session_id));
            }
        }

        // 3. Create new forked session
        let new_id = format!("sess-{}", Uuid::new_v4());
        let new_title = custom_title
            .map(|t| t.to_string())
            .unwrap_or_else(|| format!("{} (Fork)", orig_title));
        let now = Utc::now().to_rfc3339();

        tx.execute(
            "INSERT INTO sessions (id, workspace_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_id, workspace_id, new_title, now, now],
        ).map_err(|e| e.to_string())?;

        // 4. Copy messages with new IDs
        for m in msgs_to_copy {
            let new_msg_id = format!("msg-{}", Uuid::new_v4());
            tx.execute(
                "INSERT INTO messages (id, session_id, role, content, tool_calls_json, token_count, acp_message_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![new_msg_id, new_id, m.role, m.content, m.tool_calls_json, m.token_count, m.acp_message_id, m.created_at],
            ).map_err(|e| e.to_string())?;
        }

        tx.commit().map_err(|e| e.to_string())?;

        Ok(Session {
            id: new_id,
            workspace_id,
            title: new_title,
            acp_session_id: None,
            acp_engine: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Clears persisted upstream `acp_message_id` values on a session when forked locally without an ACP trajectory.
    pub fn clear_session_acp_message_ids(&self, session_id: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE messages SET acp_message_id = NULL WHERE session_id = ?1",
            params![session_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn collect_messages_from(
        conn: &Connection,
        session_id: &str,
        target_message_id: &str,
    ) -> Result<(usize, Option<String>, Vec<Message>), String> {
        let mut stmt = conn.prepare(
            "SELECT id, session_id, role, content, tool_calls_json, token_count, acp_message_id, created_at FROM messages WHERE session_id = ?1 ORDER BY created_at ASC"
        ).map_err(|e| e.to_string())?;

        let rows = stmt.query_map(params![session_id], |row| {
            Ok(Message {
                id: row.get(0)?,
                session_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                tool_calls_json: row.get(4)?,
                token_count: row.get(5)?,
                acp_message_id: row.get(6)?,
                created_at: row.get(7)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut all_messages = Vec::new();
        for r in rows {
            all_messages.push(r.map_err(|e| e.to_string())?);
        }

        if all_messages.is_empty() {
            return Ok((0, None, Vec::new()));
        }

        let target_idx = all_messages
            .iter()
            .position(|m| m.id == target_message_id)
            .unwrap_or_else(|| all_messages.len().saturating_sub(1));

        let messages_from_target = all_messages[target_idx..].to_vec();
        let target_msg = &all_messages[target_idx];
        let prev_prompt = if target_msg.role == "user" {
            Some(target_msg.content.clone())
        } else {
            None
        };

        Ok((messages_from_target.len(), prev_prompt, messages_from_target))
    }

    pub fn get_messages_from(
        &self,
        session_id: &str,
        target_message_id: &str,
    ) -> Result<(usize, Option<String>, Vec<Message>), String> {
        let conn = self.lock_conn()?;
        Self::collect_messages_from(&conn, session_id, target_message_id)
    }

    pub fn delete_messages_from(
        &self,
        session_id: &str,
        target_message_id: &str,
    ) -> Result<(usize, Option<String>, Vec<Message>), String> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        let (count, prev_prompt, messages_to_delete) =
            Self::collect_messages_from(&tx, session_id, target_message_id)?;

        if !messages_to_delete.is_empty() {
            for m in &messages_to_delete {
                tx.execute(
                    "DELETE FROM messages WHERE session_id = ?1 AND id = ?2",
                    params![session_id, m.id],
                ).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;

        Ok((count, prev_prompt, messages_to_delete))
    }

    pub fn delete_session(&self, session_id: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM messages WHERE session_id = ?1", params![session_id]).map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM sessions WHERE id = ?1", params![session_id]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_messages(&self, session_id: &str) -> Result<Vec<Message>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT id, session_id, role, content, tool_calls_json, token_count, acp_message_id, created_at FROM messages WHERE session_id = ?1 ORDER BY created_at ASC")
            .map_err(|e| e.to_string())?;

        let rows = stmt.query_map(params![session_id], |row| {
            Ok(Message {
                id: row.get(0)?,
                session_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                tool_calls_json: row.get(4)?,
                token_count: row.get(5)?,
                acp_message_id: row.get(6)?,
                created_at: row.get(7)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    /// Mirrors `shouldAutoTitleFromPrompt` in `engineModels.ts` (`agy 1.6.3`):
    /// skips greetings, brief pleasantries, and single non-code words so sessions stay untitled.
    pub fn should_auto_title_from_prompt(raw: &str) -> bool {
        const STOPWORDS: &[&str] = &[
            "hi", "hii", "hello", "hey", "hiya", "howdy", "yo", "sup", "gm", "gn",
            "good morning", "good afternoon", "good evening", "good night",
            "thanks", "thank you", "thx", "ty", "ok", "okay", "k", "kk",
            "sure", "cool", "nice", "great", "awesome", "yes", "yep", "yup",
            "no", "nope", "bye", "goodbye", "see ya", "test", "testing", "ping",
        ];
        let normalized = raw
            .trim()
            .to_lowercase()
            .trim_end_matches(['!', '.', ',', '?'])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if normalized.is_empty() || STOPWORDS.contains(&normalized.as_str()) {
            return false;
        }
        let mut words = normalized.split(' ');
        if let (Some(first), None) = (words.next(), words.next()) {
            let looks_like_code = first.chars().any(|c| {
                matches!(c, '/' | '\\' | '.' | '_' | ':' | '=' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '#' | '@' | '`' | '-')
                    || c.is_ascii_digit()
            });
            if !looks_like_code {
                return false;
            }
        }
        true
    }

    pub fn save_message(&self, msg: Message) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, tool_calls_json, token_count, acp_message_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![msg.id, msg.session_id, msg.role, msg.content, msg.tool_calls_json, msg.token_count, msg.acp_message_id, msg.created_at],
        ).map_err(|e| e.to_string())?;

        // Update session's updated_at timestamp (and atomically auto-assign title if still default & substantive)
        let now = Utc::now().to_rfc3339();
        if msg.role == "user" && Self::should_auto_title_from_prompt(&msg.content) {
            let clean: String = msg.content.split_whitespace().collect::<Vec<_>>().join(" ");
            if !clean.is_empty() {
                let char_count = clean.chars().count();
                let summary = if char_count > 32 {
                    let truncated: String = clean.chars().take(32).collect();
                    format!("{}...", truncated)
                } else {
                    clean
                };
                let _ = conn.execute(
                    "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3 AND (title = 'New Conversation' OR title = 'New Chat' OR title = '')",
                    params![summary, now, msg.session_id],
                );
            }
        }
        let _ = conn.execute("UPDATE sessions SET updated_at = ?1 WHERE id = ?2", params![now, msg.session_id]);

        Ok(())
    }

    pub fn search_fts(&self, query: &str) -> Result<Vec<SearchResult>, String> {
        let conn = self.lock_conn()?;
        let sanitized = query.replace('"', "\"\"").trim().to_string();
        if sanitized.is_empty() {
            return Ok(Vec::new());
        }

        let fts_query = format!("\"{}\"*", sanitized);
        let mut stmt = conn.prepare(
            "SELECT m.id, m.session_id, s.title, m.role, snippet(messages_fts, 2, '<b>', '</b>', '...', 15), m.created_at
             FROM messages_fts f
             JOIN messages m ON f.message_id = m.id
             JOIN sessions s ON m.session_id = s.id
             WHERE messages_fts MATCH ?1
             ORDER BY rank
             LIMIT 50"
        ).map_err(|e| e.to_string())?;

        let rows = stmt.query_map(params![fts_query], |row| {
            Ok(SearchResult {
                message_id: row.get(0)?,
                session_id: row.get(1)?,
                session_title: row.get(2)?,
                role: row.get(3)?,
                snippet: row.get(4)?,
                created_at: row.get(5)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn search_mention_sessions(
        &self,
        workspace_id: Option<&str>,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SessionMentionMatch>, String> {
        let conn = self.lock_conn()?;
        let max_results = limit.clamp(1, 50) as i64;
        let trimmed = query.trim();
        let ws_filter = workspace_id.map(str::trim).filter(|s| !s.is_empty());

        let collapse_snippet = |raw: &str| -> String {
            let no_tags = raw.replace("<b>", "").replace("</b>", "");
            let compact: String = no_tags.split_whitespace().collect::<Vec<_>>().join(" ");
            if compact.chars().count() > 110 {
                let prefix: String = compact.chars().take(107).collect();
                format!("{}...", prefix)
            } else {
                compact
            }
        };

        let mut results: Vec<SessionMentionMatch> = Vec::new();
        let mut seen = std::collections::HashSet::new();

        if trimmed.is_empty() {
            let mut stmt = conn
                .prepare(
                    "SELECT s.id, s.workspace_id, s.title,
                            COALESCE((SELECT m.content FROM messages m WHERE m.session_id = s.id ORDER BY m.created_at DESC LIMIT 1), ''),
                            s.updated_at
                     FROM sessions s
                     ORDER BY CASE WHEN ?1 IS NOT NULL AND s.workspace_id = ?1 THEN 0 ELSE 1 END, s.updated_at DESC
                     LIMIT ?2",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![ws_filter, max_results], |row| {
                    Ok(SessionMentionMatch {
                        session_id: row.get(0)?,
                        workspace_id: row.get(1)?,
                        title: row.get(2)?,
                        snippet: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let mut item = r.map_err(|e| e.to_string())?;
                item.snippet = collapse_snippet(&item.snippet);
                if seen.insert(item.session_id.clone()) {
                    results.push(item);
                }
            }
            return Ok(results);
        }

        // 1. Match session titles
        let like_pattern = format!("%{}%", trimmed.to_lowercase());
        {
            let mut stmt = conn
                .prepare(
                    "SELECT s.id, s.workspace_id, s.title,
                            COALESCE((SELECT m.content FROM messages m WHERE m.session_id = s.id ORDER BY m.created_at DESC LIMIT 1), ''),
                            s.updated_at
                     FROM sessions s
                     WHERE LOWER(s.title) LIKE ?1
                     ORDER BY CASE WHEN ?2 IS NOT NULL AND s.workspace_id = ?2 THEN 0 ELSE 1 END, s.updated_at DESC
                     LIMIT ?3",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![like_pattern, ws_filter, max_results], |row| {
                    Ok(SessionMentionMatch {
                        session_id: row.get(0)?,
                        workspace_id: row.get(1)?,
                        title: row.get(2)?,
                        snippet: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let mut item = r.map_err(|e| e.to_string())?;
                item.snippet = collapse_snippet(&item.snippet);
                if seen.insert(item.session_id.clone()) {
                    results.push(item);
                }
            }
        }

        if results.len() >= max_results as usize {
            results.truncate(max_results as usize);
            return Ok(results);
        }

        // 2. Match message content via FTS5 (quoted prefix tokens) with LIKE fallback
        let fts_tokens: Vec<String> = trimmed
            .split_whitespace()
            .map(|t| t.replace('"', ""))
            .filter(|t| !t.is_empty())
            .map(|t| format!("\"{}\"*", t))
            .collect();

        let mut fts_succeeded = false;
        if !fts_tokens.is_empty() {
            let fts_query = fts_tokens.join(" ");
            if let Ok(mut stmt) = conn.prepare(
                "SELECT s.id, s.workspace_id, s.title,
                        snippet(messages_fts, 2, '<b>', '</b>', '...', 14),
                        s.updated_at
                 FROM messages_fts f
                 JOIN messages m ON f.message_id = m.id
                 JOIN sessions s ON m.session_id = s.id
                 WHERE messages_fts MATCH ?1
                 ORDER BY CASE WHEN ?2 IS NOT NULL AND s.workspace_id = ?2 THEN 0 ELSE 1 END, rank
                 LIMIT ?3",
            ) {
                if let Ok(rows) = stmt.query_map(params![fts_query, ws_filter, max_results * 2], |row| {
                    Ok(SessionMentionMatch {
                        session_id: row.get(0)?,
                        workspace_id: row.get(1)?,
                        title: row.get(2)?,
                        snippet: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                }) {
                    fts_succeeded = true;
                    for r in rows.flatten() {
                        let mut item = r;
                        item.snippet = collapse_snippet(&item.snippet);
                        if seen.insert(item.session_id.clone()) {
                            results.push(item);
                            if results.len() >= max_results as usize {
                                break;
                            }
                        }
                    }
                }
            }
        }

        if (!fts_succeeded || results.is_empty()) && results.len() < max_results as usize {
            let mut stmt = conn
                .prepare(
                    "SELECT s.id, s.workspace_id, s.title, m.content, s.updated_at
                     FROM messages m
                     JOIN sessions s ON m.session_id = s.id
                     WHERE LOWER(m.content) LIKE ?1
                     ORDER BY CASE WHEN ?2 IS NOT NULL AND s.workspace_id = ?2 THEN 0 ELSE 1 END, m.created_at DESC
                     LIMIT ?3",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![like_pattern, ws_filter, max_results], |row| {
                    Ok(SessionMentionMatch {
                        session_id: row.get(0)?,
                        workspace_id: row.get(1)?,
                        title: row.get(2)?,
                        snippet: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let mut item = r.map_err(|e| e.to_string())?;
                item.snippet = collapse_snippet(&item.snippet);
                if seen.insert(item.session_id.clone()) {
                    results.push(item);
                    if results.len() >= max_results as usize {
                        break;
                    }
                }
            }
        }

        results.truncate(max_results as usize);
        Ok(results)
    }

    pub fn get_session_context_excerpt(
        &self,
        session_id: &str,
        max_chars: usize,
    ) -> Result<Option<String>, String> {
        let conn = self.lock_conn()?;
        let mut title_stmt = conn
            .prepare("SELECT title FROM sessions WHERE id = ?1")
            .map_err(|e| e.to_string())?;
        let title_opt: Option<String> = {
            let mut rows = title_stmt.query(params![session_id]).map_err(|e| e.to_string())?;
            if let Some(row) = rows.next().map_err(|e| e.to_string())? {
                Some(row.get(0).map_err(|e| e.to_string())?)
            } else {
                None
            }
        };
        let Some(title) = title_opt else {
            return Ok(None);
        };

        let mut msg_stmt = conn
            .prepare(
                "SELECT role, content FROM messages WHERE session_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = msg_stmt
            .query_map(params![session_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;

        let mut all_msgs: Vec<(String, String)> = Vec::new();
        for r in rows {
            all_msgs.push(r.map_err(|e| e.to_string())?);
        }
        if all_msgs.is_empty() {
            return Ok(Some(format!(
                "[Past Conversation Reference: \"{}\" (id: {}) — no saved messages yet]",
                title, session_id
            )));
        }

        let mut chunks: Vec<String> = Vec::new();
        let mut used_chars = 0usize;
        for (role, content) in all_msgs.iter().rev() {
            let trimmed = content.trim();
            if trimmed.is_empty() {
                continue;
            }
            let role_label = match role.as_str() {
                "user" => "User",
                "assistant" => "Assistant",
                _ => "System",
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
            let added = formatted.len() + if chunks.is_empty() { 0 } else { 2 };
            if !chunks.is_empty() && used_chars + added > max_chars {
                break;
            }
            used_chars += added;
            chunks.push(formatted);
        }

        chunks.reverse();
        Ok(Some(format!(
            "[Referenced Past Conversation: \"{}\" (id: {})]\n{}\n[End Referenced Conversation]",
            title,
            session_id,
            chunks.join("\n\n")
        )))
    }

    pub fn list_prompts(&self) -> Result<Vec<PromptTemplate>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT id, title, category, content FROM prompts ORDER BY category, title")
            .map_err(|e| e.to_string())?;

        let rows = stmt.query_map([], |row| {
            Ok(PromptTemplate {
                id: row.get(0)?,
                title: row.get(1)?,
                category: row.get(2)?,
                content: row.get(3)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT value FROM app_settings WHERE key = ?1").map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![key]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            Ok(Some(row.get(0).map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO app_settings (key, value) VALUES (?1, ?2)",
            params![key, value],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Returns `(YYYY-MM-DD, estimated_or_recorded_tokens)` for all assistant/user messages in SQLite.
    pub fn list_all_message_daily_stats(&self) -> Vec<(String, i64)> {
        let Ok(conn) = self.lock_conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT substr(created_at, 1, 10), CASE WHEN token_count > 0 THEN token_count ELSE MAX(1, length(content) / 4) END FROM messages WHERE length(created_at) >= 10",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |row| {
            let day: String = row.get(0)?;
            let toks: i64 = row.get(1)?;
            Ok((day, toks))
        }) else {
            return Vec::new();
        };
        rows.flatten().collect()
    }

    #[cfg(test)]
    pub fn new_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let manager = Self {
            conn: Mutex::new(conn),
        };
        manager.init_tables().map_err(|e| format!("DB Migration Error: {}", e))?;
        manager.seed_defaults().map_err(|e| format!("DB Seed Error: {}", e))?;
        Ok(manager)
    }
}

fn dirs_fallback() -> std::io::Result<PathBuf> {
    Ok(crate::process_manager::resolve_app_data_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_delete_messages_from_rewind() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let ws_id = format!("ws-{}", Uuid::new_v4());

        db.save_workspace(Workspace {
            id: ws_id.clone(),
            name: "Test WS".to_string(),
            path: "C:\\tmp".to_string(),
            model: "gemini-2.5-pro".to_string(),
            system_prompt: None,
            approval_mode: Some("default".to_string()),
            track_file_changes: None,
            reasoning_effort: None,
            sandbox_enabled: None,
            agent_name: None,
            additional_dirs: None,
            created_at: Utc::now().to_rfc3339(),
        }).unwrap();

        let sess = db.create_session(&ws_id, "Rewind Session").unwrap();
        let sess_id = sess.id;

        let id1 = format!("msg-{}", Uuid::new_v4());
        let id2 = format!("msg-{}", Uuid::new_v4());
        let id3 = format!("msg-{}", Uuid::new_v4());
        let id4 = format!("msg-{}", Uuid::new_v4());

        let msg1 = Message {
            id: id1.clone(),
            session_id: sess_id.clone(),
            role: "user".to_string(),
            content: "First user prompt".to_string(),
            tool_calls_json: None,
            token_count: 10,
            acp_message_id: None,
            created_at: "2026-10-24T10:00:00Z".to_string(),
        };
        let msg2 = Message {
            id: id2.clone(),
            session_id: sess_id.clone(),
            role: "assistant".to_string(),
            content: "First assistant response".to_string(),
            tool_calls_json: None,
            token_count: 20,
            acp_message_id: None,
            created_at: "2026-10-24T10:01:00Z".to_string(),
        };
        let msg3 = Message {
            id: id3.clone(),
            session_id: sess_id.clone(),
            role: "user".to_string(),
            content: "Second user prompt to rewind".to_string(),
            tool_calls_json: None,
            token_count: 15,
            acp_message_id: None,
            created_at: "2026-10-24T10:02:00Z".to_string(),
        };
        let msg4 = Message {
            id: id4.clone(),
            session_id: sess_id.clone(),
            role: "assistant".to_string(),
            content: "Second assistant response".to_string(),
            tool_calls_json: None,
            token_count: 30,
            acp_message_id: None,
            created_at: "2026-10-24T10:03:00Z".to_string(),
        };

        db.save_message(msg1).unwrap();
        db.save_message(msg2).unwrap();
        db.save_message(msg3).unwrap();
        db.save_message(msg4).unwrap();

        assert_eq!(db.list_messages(&sess_id).unwrap().len(), 4);

        // Rewind from msg3
        let (deleted, prompt, deleted_msgs) = db.delete_messages_from(&sess_id, &id3).unwrap();
        assert_eq!(deleted, 2);
        assert_eq!(deleted_msgs.len(), 2);
        assert_eq!(deleted_msgs[0].id, id3);
        assert_eq!(deleted_msgs[1].id, id4);
        assert_eq!(prompt, Some("Second user prompt to rewind".to_string()));

        let remaining = db.list_messages(&sess_id).unwrap();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[0].id, id1);
        assert_eq!(remaining[1].id, id2);

        // Test fallback rewind when non-existent ID is passed (e.g. temp- id)
        let (fallback_deleted, fallback_prompt, fallback_msgs) = db.delete_messages_from(&sess_id, "temp-unknown-id").unwrap();
        assert_eq!(fallback_deleted, 1);
        assert_eq!(fallback_msgs.len(), 1);
        assert_eq!(fallback_prompt, None); // id2 was assistant, so None
        assert_eq!(db.list_messages(&sess_id).unwrap().len(), 1);
    }

    #[test]
    fn test_db_init_and_seed() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let workspaces = db.list_workspaces().expect("failed to list workspaces");
        assert_eq!(workspaces.len(), 1);
        assert_eq!(workspaces[0].name, "Personal");

        let prompts = db.list_prompts().expect("failed to list prompts");
        assert!(prompts.len() >= 6);
    }

    #[test]
    fn test_session_message_and_fts5_search() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let session = db.create_session("ws-personal", "Architecture Review").expect("failed to create session");

        let msg = Message {
            id: "msg-test-1".to_string(),
            session_id: session.id.clone(),
            role: "assistant".to_string(),
            content: "We discovered forty-two validator functions in the codebase.".to_string(),
            tool_calls_json: None,
            token_count: 12,
            acp_message_id: None,
            created_at: Utc::now().to_rfc3339(),
        };
        db.save_message(msg).expect("failed to save message");

        let results = db.search_fts("validator").expect("FTS search failed");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].session_id, session.id);
        assert!(results[0].snippet.contains("validator"));
    }

    #[test]
    fn test_workspace_crud_and_cascade_delete() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");

        // 1. Create custom workspace
        let now = Utc::now().to_rfc3339();
        let ws = Workspace {
            id: "ws-custom".to_string(),
            name: "Alpha Project".to_string(),
            path: "C:\\Alpha".to_string(),
            model: "gemini-2.5-pro".to_string(),
            system_prompt: Some("Custom system instruction".to_string()),
            approval_mode: None,
            track_file_changes: None,
            reasoning_effort: None,
            sandbox_enabled: None,
            agent_name: None,
            additional_dirs: None,
            created_at: now.clone(),
        };
        db.save_workspace(ws).expect("failed to save workspace");

        let workspaces = db.list_workspaces().unwrap();
        assert_eq!(workspaces.len(), 2); // Personal + Alpha Project
        let personal = workspaces.iter().find(|w| w.id == "ws-personal").unwrap();
        assert_eq!(personal.approval_mode.as_deref(), Some("default"));
        let found = workspaces.into_iter().find(|w| w.id == "ws-custom").unwrap();
        assert_eq!(found.name, "Alpha Project");
        assert_eq!(found.model, "gemini-2.5-pro");
        assert_eq!(found.approval_mode.as_deref(), Some("default"));

        // 2. Update workspace (ON CONFLICT)
        let updated_ws = Workspace {
            id: "ws-custom".to_string(),
            name: "Alpha Project Updated".to_string(),
            path: "C:\\AlphaV2".to_string(),
            model: "gemini-3.5-flash".to_string(),
            system_prompt: None,
            approval_mode: Some("yolo".to_string()),
            track_file_changes: Some(true),
            reasoning_effort: Some("high".to_string()),
            sandbox_enabled: Some(true),
            agent_name: Some("reviewer".to_string()),
            additional_dirs: Some("../shared".to_string()),
            created_at: now,
        };
        db.save_workspace(updated_ws).expect("failed to update workspace");
        let workspaces_v2 = db.list_workspaces().unwrap();
        let updated = workspaces_v2.into_iter().find(|w| w.id == "ws-custom").unwrap();
        assert_eq!(updated.name, "Alpha Project Updated");
        assert_eq!(updated.path, "C:\\AlphaV2");
        assert_eq!(updated.model, "gemini-3.5-flash");
        assert_eq!(updated.approval_mode.as_deref(), Some("yolo"));

        // 3. Create child session and message
        let session = db.create_session("ws-custom", "Sprint 1 Discussion").expect("failed to create session");
        let msg = Message {
            id: "msg-alpha-1".to_string(),
            session_id: session.id.clone(),
            role: "user".to_string(),
            content: "What is the sprint velocity?".to_string(),
            tool_calls_json: None,
            token_count: 6,
            acp_message_id: None,
            created_at: Utc::now().to_rfc3339(),
        };
        db.save_message(msg).expect("failed to save message");

        assert_eq!(db.list_sessions("ws-custom").unwrap().len(), 1);
        assert_eq!(db.list_messages(&session.id).unwrap().len(), 1);

        // 4. Delete workspace and verify relational cascade delete
        db.delete_workspace("ws-custom").expect("failed to delete workspace");
        let remaining_ws = db.list_workspaces().unwrap();
        assert_eq!(remaining_ws.len(), 1); // Only Personal remains
        assert!(!remaining_ws.iter().any(|w| w.id == "ws-custom"));

        // Sessions and messages must be cascaded
        assert_eq!(db.list_sessions("ws-custom").unwrap().len(), 0);
        assert_eq!(db.list_messages(&session.id).unwrap().len(), 0);
    }

    #[test]
    fn test_fts5_cleanup_on_delete() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let session = db.create_session("ws-personal", "FTS Cleanup Test").expect("failed to create session");

        let msg = Message {
            id: "msg-fts-unique".to_string(),
            session_id: session.id.clone(),
            role: "assistant".to_string(),
            content: "The quantum xylophone resonance frequency is 432 Hz.".to_string(),
            tool_calls_json: None,
            token_count: 10,
            acp_message_id: None,
            created_at: Utc::now().to_rfc3339(),
        };
        db.save_message(msg).expect("failed to save message");

        // Verify FTS finds it
        let before_del = db.search_fts("xylophone").expect("FTS search failed");
        assert_eq!(before_del.len(), 1);

        // Delete session (which deletes messages)
        db.delete_session(&session.id).expect("failed to delete session");

        // Verify FTS no longer returns deleted message
        let after_del = db.search_fts("xylophone").expect("FTS search failed");
        assert_eq!(after_del.len(), 0);
    }

    #[test]
    fn test_session_rename() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let session = db.create_session("ws-personal", "Draft Title").expect("failed to create session");
        assert_eq!(session.title, "Draft Title");

        db.rename_session(&session.id, "Finalized Architecture Plan").expect("failed to rename session");
        let sessions = db.list_sessions("ws-personal").unwrap();
        let target = sessions.into_iter().find(|s| s.id == session.id).expect("session not found");
        assert_eq!(target.title, "Finalized Architecture Plan");
    }

    #[test]
    fn test_app_settings_get_set() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        assert_eq!(db.get_setting("gemini_auth_mode").unwrap(), None);

        db.set_setting("gemini_auth_mode", "vertex_ai").unwrap();
        assert_eq!(db.get_setting("gemini_auth_mode").unwrap().as_deref(), Some("vertex_ai"));

        db.set_setting("gemini_auth_mode", "api_key").unwrap();
        assert_eq!(db.get_setting("gemini_auth_mode").unwrap().as_deref(), Some("api_key"));
    }

    #[test]
    fn test_save_user_message_auto_assigns_new_conversation_title() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let session = db.create_session("ws-personal", "New Conversation").expect("failed to create session");
        assert_eq!(session.title, "New Conversation");

        let user_msg = Message {
            id: "msg-user-1".to_string(),
            session_id: session.id.clone(),
            role: "user".to_string(),
            content: "Build a reactive Svelte 5 dashboard with SQLite FTS5".to_string(),
            tool_calls_json: None,
            token_count: 10,
            acp_message_id: None,
            created_at: Utc::now().to_rfc3339(),
        };
        db.save_message(user_msg).expect("failed to save user message");

        let sessions = db.list_sessions("ws-personal").unwrap();
        let updated = sessions.into_iter().find(|s| s.id == session.id).expect("session not found");
        assert_eq!(updated.title, "Build a reactive Svelte 5 dashbo...");

        // Subsequent user messages must not overwrite an already-assigned title
        let follow_up_msg = Message {
            id: "msg-user-2".to_string(),
            session_id: session.id.clone(),
            role: "user".to_string(),
            content: "Now add dark mode support".to_string(),
            tool_calls_json: None,
            token_count: 5,
            acp_message_id: None,
            created_at: Utc::now().to_rfc3339(),
        };
        db.save_message(follow_up_msg).expect("failed to save follow-up message");

        let sessions_after = db.list_sessions("ws-personal").unwrap();
        let after = sessions_after.into_iter().find(|s| s.id == session.id).expect("session not found");
        assert_eq!(after.title, "Build a reactive Svelte 5 dashbo...");

        // Greetings and single non-code words leave a new session untitled (agy 1.6.3)
        let greet_session = db.create_session("ws-personal", "New Conversation").unwrap();
        db.save_message(Message {
            id: "msg-greet".to_string(),
            session_id: greet_session.id.clone(),
            role: "user".to_string(),
            content: "Hello!".to_string(),
            tool_calls_json: None,
            token_count: 2,
            acp_message_id: None,
            created_at: Utc::now().to_rfc3339(),
        }).unwrap();
        let greet_after = db.list_sessions("ws-personal").unwrap().into_iter().find(|s| s.id == greet_session.id).unwrap();
        assert_eq!(greet_after.title, "New Conversation");
    }

    #[test]
    fn test_fork_session() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let session = db.create_session("ws-personal", "Original Session").expect("failed to create session");

        let msg1 = Message {
            id: "msg-1".to_string(),
            session_id: session.id.clone(),
            role: "user".to_string(),
            content: "Hello from turn 1".to_string(),
            tool_calls_json: None,
            token_count: 5,
            acp_message_id: None,
            created_at: "2026-01-01T10:00:00Z".to_string(),
        };
        let msg2 = Message {
            id: "msg-2".to_string(),
            session_id: session.id.clone(),
            role: "assistant".to_string(),
            content: "Reply to turn 1".to_string(),
            tool_calls_json: None,
            token_count: 10,
            acp_message_id: Some("acp-turn-1".to_string()),
            created_at: "2026-01-01T10:00:05Z".to_string(),
        };
        let msg3 = Message {
            id: "msg-3".to_string(),
            session_id: session.id.clone(),
            role: "user".to_string(),
            content: "Hello from turn 2".to_string(),
            tool_calls_json: None,
            token_count: 5,
            acp_message_id: None,
            created_at: "2026-01-01T10:01:00Z".to_string(),
        };
        db.save_message(msg1).unwrap();
        db.save_message(msg2).unwrap();
        db.save_message(msg3).unwrap();

        let forked = db.fork_session(&session.id, Some("msg-2"), None).expect("failed to fork session");
        assert_eq!(forked.workspace_id, "ws-personal");
        assert_eq!(forked.title, "Original Session (Fork)");
        assert_ne!(forked.id, session.id);

        let forked_msgs = db.list_messages(&forked.id).expect("failed to list forked messages");
        assert_eq!(forked_msgs.len(), 2);
        assert_eq!(forked_msgs[0].content, "Hello from turn 1");
        assert_eq!(forked_msgs[1].content, "Reply to turn 1");
        assert_eq!(forked_msgs[1].acp_message_id.as_deref(), Some("acp-turn-1"));
        assert_ne!(forked_msgs[0].id, "msg-1");
        assert_ne!(forked_msgs[1].id, "msg-2");
    }

    #[test]
    fn test_fork_session_entire_history_and_custom_title() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let session = db.create_session("ws-personal", "Full Conversation").expect("failed to create session");

        let msg1 = Message {
            id: "msg-a".to_string(),
            session_id: session.id.clone(),
            role: "user".to_string(),
            content: "Question A".to_string(),
            tool_calls_json: None,
            token_count: 5,
            acp_message_id: None,
            created_at: "2026-01-01T10:00:00Z".to_string(),
        };
        let msg2 = Message {
            id: "msg-b".to_string(),
            session_id: session.id.clone(),
            role: "assistant".to_string(),
            content: "Answer B".to_string(),
            tool_calls_json: None,
            token_count: 8,
            acp_message_id: None,
            created_at: "2026-01-01T10:00:05Z".to_string(),
        };
        db.save_message(msg1).unwrap();
        db.save_message(msg2).unwrap();

        // Fork entire session with explicit custom title
        let forked = db.fork_session(&session.id, None, Some("Branch Alpha")).expect("fork failed");
        assert_eq!(forked.title, "Branch Alpha");
        assert_ne!(forked.id, session.id);

        let forked_msgs = db.list_messages(&forked.id).expect("failed to list forked messages");
        assert_eq!(forked_msgs.len(), 2);
        assert_eq!(forked_msgs[0].content, "Question A");
        assert_eq!(forked_msgs[1].content, "Answer B");

        // Forking with an unknown target message ID should return an error
        let err_fork = db.fork_session(&session.id, Some("msg-unknown"), None);
        assert!(err_fork.is_err());
    }

    #[test]
    fn test_workspace_extended_fields_and_session_acp_binding() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let ws = Workspace {
            id: "ws-ext".to_string(),
            name: "Extended WS".to_string(),
            path: "C:\\Ext".to_string(),
            model: "gemini-4-hydrogen-high".to_string(),
            system_prompt: Some("Follow strict patterns".to_string()),
            approval_mode: Some("auto".to_string()),
            track_file_changes: Some(true),
            reasoning_effort: Some("xhigh".to_string()),
            sandbox_enabled: Some(true),
            agent_name: Some("architect".to_string()),
            additional_dirs: Some("C:\\Shared;../common".to_string()),
            created_at: Utc::now().to_rfc3339(),
        };
        db.save_workspace(ws).expect("save extended workspace failed");

        let found = db.list_workspaces().unwrap().into_iter().find(|w| w.id == "ws-ext").unwrap();
        assert_eq!(found.approval_mode.as_deref(), Some("auto"));
        assert_eq!(found.reasoning_effort.as_deref(), Some("xhigh"));
        assert_eq!(found.sandbox_enabled, Some(true));
        assert_eq!(found.agent_name.as_deref(), Some("architect"));
        assert_eq!(found.additional_dirs.as_deref(), Some("C:\\Shared;../common"));

        let session = db.create_session("ws-ext", "ACP Resume Test").unwrap();
        assert!(session.acp_session_id.is_none());
        assert!(session.acp_engine.is_none());

        db.update_session_acp_binding(&session.id, Some("acp-uuid-123"), Some("agy")).unwrap();
        let reloaded = db.get_session(&session.id).unwrap().unwrap();
        assert_eq!(reloaded.acp_session_id.as_deref(), Some("acp-uuid-123"));
        assert_eq!(reloaded.acp_engine.as_deref(), Some("agy"));

        // Forked sessions must start with clean ACP bindings
        let forked = db.fork_session(&session.id, None, None).unwrap();
        assert!(forked.acp_session_id.is_none());
        assert!(forked.acp_engine.is_none());

        // Clearing binding sets both back to None
        db.update_session_acp_binding(&session.id, None, None).unwrap();
        let cleared = db.get_session(&session.id).unwrap().unwrap();
        assert!(cleared.acp_session_id.is_none());
        assert!(cleared.acp_engine.is_none());

        assert!(db.get_workspace("ws-ext").unwrap().is_some());
        assert!(db.get_workspace("ws-does-not-exist").unwrap().is_none());

        // Verify performance indexes and pragmas were applied
        let conn = db.lock_conn().unwrap();
        let idx_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name IN ('idx_sessions_workspace_updated', 'idx_messages_session_created')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx_count, 2);
        let busy_timeout: i64 = conn
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(busy_timeout, 5000);
    }

    #[test]
    fn test_search_mention_sessions_and_excerpt() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let s1 = db.create_session("ws-personal", "Rate Limiter Design").unwrap();
        let s2 = db.create_session("ws-personal", "UI Polish").unwrap();

        db.save_message(Message {
            id: "m-rl-1".to_string(),
            session_id: s1.id.clone(),
            role: "user".to_string(),
            content: "How should we implement token bucket rate limiting in Rust?".to_string(),
            tool_calls_json: None,
            token_count: 10,
            acp_message_id: None,
            created_at: "2026-12-01T10:00:00Z".to_string(),
        })
        .unwrap();
        db.save_message(Message {
            id: "m-rl-2".to_string(),
            session_id: s1.id.clone(),
            role: "assistant".to_string(),
            content: "Use a sliding window counter backed by Tokio mutex.".to_string(),
            tool_calls_json: None,
            token_count: 12,
            acp_message_id: None,
            created_at: "2026-12-01T10:00:05Z".to_string(),
        })
        .unwrap();
        db.save_message(Message {
            id: "m-ui-1".to_string(),
            session_id: s2.id.clone(),
            role: "user".to_string(),
            content: "Adjust sidebar padding.".to_string(),
            tool_calls_json: None,
            token_count: 5,
            acp_message_id: None,
            created_at: "2026-12-01T11:00:00Z".to_string(),
        })
        .unwrap();

        // Empty query returns recent sessions
        let recent = db.search_mention_sessions(Some("ws-personal"), "", 10).unwrap();
        assert_eq!(recent.len(), 2);

        // Query matching title and FTS content
        let by_title = db.search_mention_sessions(Some("ws-personal"), "Rate Limiter", 10).unwrap();
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].session_id, s1.id);

        let by_fts = db.search_mention_sessions(Some("ws-personal"), "sliding window", 10).unwrap();
        assert_eq!(by_fts.len(), 1);
        assert_eq!(by_fts[0].session_id, s1.id);
        assert!(!by_fts[0].snippet.contains("<b>"));

        // Excerpt formats chronological recap cleanly
        let excerpt = db.get_session_context_excerpt(&s1.id, 4000).unwrap().unwrap();
        assert!(excerpt.contains("Rate Limiter Design"));
        assert!(excerpt.contains("[User]: How should we implement token bucket"));
        assert!(excerpt.contains("[Assistant]: Use a sliding window counter"));
        assert!(db.get_session_context_excerpt("nonexistent-session", 4000).unwrap().is_none());

        // Punctuation-heavy query falls back gracefully without FTS5 syntax failure,
        // and active workspace matches rank ahead of secondary workspaces.
        db.save_workspace(Workspace {
            id: "ws-other".to_string(),
            name: "Other WS".to_string(),
            path: "C:\\Other".to_string(),
            model: "auto".to_string(),
            system_prompt: None,
            approval_mode: Some("default".to_string()),
            track_file_changes: None,
            reasoning_effort: None,
            sandbox_enabled: None,
            agent_name: None,
            additional_dirs: None,
            created_at: Utc::now().to_rfc3339(),
        })
        .unwrap();
        let s_other = db.create_session("ws-other", "Padding Study").unwrap();
        db.save_message(Message {
            id: "m-other-1".to_string(),
            session_id: s_other.id.clone(),
            role: "user".to_string(),
            content: "Review src/lib/padding-rules.ts token bucket".to_string(),
            tool_calls_json: None,
            token_count: 8,
            acp_message_id: None,
            created_at: "2026-12-02T12:00:00Z".to_string(),
        })
        .unwrap();

        let punct = db.search_mention_sessions(Some("ws-personal"), "src/lib/padding-rules.ts", 10).unwrap();
        assert_eq!(punct.len(), 1);
        assert_eq!(punct[0].session_id, s_other.id);

        let prioritized = db.search_mention_sessions(Some("ws-personal"), "token bucket", 10).unwrap();
        assert_eq!(prioritized.len(), 2);
        assert_eq!(prioritized[0].session_id, s1.id);
    }

    #[test]
    fn test_list_all_message_daily_stats() {
        let db = DbManager::new_in_memory().expect("in-memory db initialization failed");
        let s = db.create_session("ws-personal", "Token Stats Test").unwrap();

        db.save_message(Message {
            id: "stat-1".to_string(),
            session_id: s.id.clone(),
            role: "assistant".to_string(),
            content: "recorded tokens".to_string(),
            tool_calls_json: None,
            token_count: 1500,
            acp_message_id: None,
            created_at: "2026-12-10T09:15:00Z".to_string(),
        })
        .unwrap();
        db.save_message(Message {
            id: "stat-2".to_string(),
            session_id: s.id.clone(),
            role: "user".to_string(),
            content: "twenty_characters_!!".to_string(), // 20 bytes -> 20/4 = 5 fallback tokens
            tool_calls_json: None,
            token_count: 0,
            acp_message_id: None,
            created_at: "2026-12-11T10:00:00Z".to_string(),
        })
        .unwrap();

        let stats = db.list_all_message_daily_stats();
        assert!(stats.contains(&("2026-12-10".to_string(), 1500)));
        assert!(stats.contains(&("2026-12-11".to_string(), 5)));
    }
}
