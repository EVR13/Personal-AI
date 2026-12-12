use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use tauri::AppHandle;

use super::{
    MEMORY_FOLDER, database_error, fingerprint, list_saved_memories, memory_fact,
    normalize_memory_name, open_database, open_memory_folder, read_memory_bytes, read_note_text,
    resolve_note_file, save_memory, selected_vault_path, vault_scope,
};
use crate::connection_settings::ConnectionSettings;
use crate::lm_studio;
use crate::memory_suggestion::allows_memory_suggestion;

const DIRECTIONS: &str = include_str!("../../context/07-chat-learning/CONTEXT.md");
const MAX_RESPONSE_BYTES: usize = 8192;

struct Vault {
    selected_path: String,
    root: PathBuf,
    scope: [u8; 32],
}

pub(crate) struct LearningTarget {
    scope: [u8; 32],
    revision: i64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Decision {
    Skip,
    RememberPreference,
    RememberWorkflow,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelDecision {
    decision: Decision,
}

#[derive(serde::Serialize)]
pub(crate) struct LearningEntry {
    created_ms: i64,
    model: String,
    outcome: String,
    memory_kind: Option<String>,
    path: Option<String>,
}

#[derive(serde::Serialize)]
pub(crate) struct LearningView {
    vault: Option<String>,
    enabled: bool,
    entries: Vec<LearningEntry>,
}

pub(crate) struct LearningResult {
    pub path: Option<String>,
    pub status: &'static str,
}

fn selected_vault(db: &Connection) -> Result<Option<Vault>, String> {
    let Some(selected_path) = selected_vault_path(db)? else {
        return Ok(None);
    };
    let Ok(root) = fs::canonicalize(&selected_path) else {
        return Ok(None);
    };
    if !root.is_dir() {
        return Ok(None);
    }

    let scope = vault_scope(&root);
    Ok(Some(Vault {
        selected_path,
        root,
        scope,
    }))
}

fn enabled_revision(db: &Connection, scope: &[u8; 32]) -> Result<Option<i64>, String> {
    db.query_row(
        "SELECT revision FROM learning_consent WHERE vault_scope = ?1 AND enabled = 1",
        [scope.as_slice()],
        |row| row.get(0),
    )
    .optional()
    .map_err(database_error)
}

pub(crate) async fn capture(app: AppHandle) -> Result<Option<LearningTarget>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = open_database(&app)?;
        let Some(vault) = selected_vault(&db)? else {
            return Ok(None);
        };
        Ok(
            enabled_revision(&db, &vault.scope)?.map(|revision| LearningTarget {
                scope: vault.scope,
                revision,
            }),
        )
    })
    .await
    .map_err(|_| "Could not check automatic learning access.".to_owned())?
}

fn target_vault(db: &Connection, target: &LearningTarget) -> Result<Option<Vault>, String> {
    let Some(vault) = selected_vault(db)? else {
        return Ok(None);
    };

    if vault.scope != target.scope || enabled_revision(db, &vault.scope)? != Some(target.revision) {
        return Ok(None);
    }

    Ok(Some(vault))
}

pub(crate) fn eligible(message: &str) -> bool {
    (12..=220).contains(&message.encode_utf16().count())
        && !message.chars().any(char::is_control)
        && !message.contains(['<', '>', '[', ']'])
        && !message.contains("://")
        && message.chars().filter(char::is_ascii_digit).count() < 7
        && allows_memory_suggestion(message)
}

fn parse_decision(body: &[u8]) -> Option<Decision> {
    let response: serde_json::Value = serde_json::from_slice(body).ok()?;
    let choice = &response["choices"][0];
    if choice["finish_reason"].as_str()? != "stop" {
        return None;
    }
    let parsed: ModelDecision =
        serde_json::from_str(choice["message"]["content"].as_str()?).ok()?;
    Some(parsed.decision)
}

pub(crate) async fn decide(settings: &ConnectionSettings, message: &str) -> Option<Decision> {
    let mut response = lm_studio::request(
        reqwest::Method::POST,
        settings.port,
        "/v1/chat/completions",
        Duration::from_secs(12),
    )
    .ok()?
    .json(&serde_json::json!({
        "model": &settings.model,
        "messages": [
            { "role": "system", "content": DIRECTIONS.trim() },
            { "role": "user", "content": serde_json::json!({ "statement": message }).to_string() }
        ],
        "response_format": {
            "type": "json_schema",
            "json_schema": {
                "name": "evr_chat_learning",
                "schema": {
                    "type": "object",
                    "properties": {
                        "decision": {
                            "type": "string",
                            "enum": ["skip", "remember_preference", "remember_workflow"]
                        }
                    },
                    "required": ["decision"],
                    "additionalProperties": false
                }
            }
        },
        "stream": false,
        "temperature": 0,
        "max_tokens": 128
    }))
    .send()
    .await
    .ok()?
    .error_for_status()
    .ok()?;

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    parse_decision(&body)
}

fn evidence_key(text: &str) -> [u8; 32] {
    let normalized = text
        .trim()
        .trim_end_matches(['.', '!'])
        .trim()
        .to_lowercase();
    fingerprint(&[normalized.as_bytes()])
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

fn record_status(
    db: &Connection,
    scope: &[u8; 32],
    model: &str,
    outcome: &str,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO learning_history (vault_scope, created_ms, model, outcome)
         VALUES (?1, ?2, ?3, ?4)",
        params![scope.as_slice(), now_ms(), model, outcome],
    )
    .map_err(database_error)?;
    Ok(())
}

fn finish(
    app: &AppHandle,
    target: LearningTarget,
    model: &str,
    message: &str,
    decision: Option<Decision>,
) -> Result<LearningResult, String> {
    let no_path = |status| LearningResult { path: None, status };
    let mut db = open_database(app)?;
    let transaction = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let Some(vault) = target_vault(&transaction, &target)? else {
        return Ok(no_path("Learning stopped because vault access changed."));
    };

    let kind = match decision {
        Some(Decision::RememberPreference) => "preference",
        Some(Decision::RememberWorkflow) => "workflow",
        Some(Decision::Skip) => {
            record_status(&transaction, &vault.scope, model, "skipped")?;
            transaction.commit().map_err(database_error)?;
            return Ok(no_path("EVR chose to skip this memory."));
        }
        None => {
            record_status(&transaction, &vault.scope, model, "unavailable")?;
            transaction.commit().map_err(database_error)?;
            return Ok(no_path("The local learning check could not finish."));
        }
    };

    let key = evidence_key(message);
    if list_saved_memories(&vault.root)?
        .notes
        .iter()
        .any(|note| !note.truncated && evidence_key(&note.fact) == key)
    {
        record_status(&transaction, &vault.scope, model, "duplicate")?;
        transaction.commit().map_err(database_error)?;
        return Ok(no_path("This memory is already saved."));
    }

    let suffix: String = key[..16].iter().map(|byte| format!("{byte:02x}")).collect();
    let name = format!("auto-{suffix}");
    let reserved = transaction
        .execute(
            "INSERT OR IGNORE INTO learning_history
                (vault_scope, created_ms, model, outcome, memory_kind, note_name, evidence_key)
             VALUES (?1, ?2, ?3, 'pending', ?4, ?5, ?6)",
            params![
                vault.scope.as_slice(),
                now_ms(),
                model,
                kind,
                &name,
                key.as_slice()
            ],
        )
        .map_err(database_error)?;

    if reserved == 0 {
        record_status(&transaction, &vault.scope, model, "duplicate")?;
        transaction.commit().map_err(database_error)?;
        return Ok(no_path(
            "EVR has already handled this statement for this vault.",
        ));
    }

    let id = transaction.last_insert_rowid();
    transaction.commit().map_err(database_error)?;

    // The pending record survives an interruption. Recheck permission under
    // the settings write lock immediately before creating the Markdown file.
    let transaction = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let Some(vault) = target_vault(&transaction, &target)? else {
        transaction
            .execute(
                "UPDATE learning_history
                 SET outcome = 'cancelled', note_name = NULL, evidence_key = NULL
                 WHERE id = ?1",
                [id],
            )
            .map_err(database_error)?;
        transaction.commit().map_err(database_error)?;
        return Ok(no_path("Learning stopped because vault access changed."));
    };

    let path = save_memory(&vault.root, &name, message).ok();
    let outcome = if path.is_some() { "saved" } else { "failed" };
    transaction
        .execute(
            "UPDATE learning_history
             SET outcome = ?2,
                 evidence_key = CASE WHEN ?2 = 'saved' THEN evidence_key END
             WHERE id = ?1",
            params![id, outcome],
        )
        .map_err(database_error)?;
    transaction.commit().map_err(database_error)?;

    let status = if path.is_some() {
        "EVR saved a memory. See Learning history in Settings."
    } else {
        "EVR chose a memory but could not save it."
    };
    Ok(LearningResult { path, status })
}

pub(crate) async fn record(
    app: AppHandle,
    target: LearningTarget,
    model: String,
    message: String,
    decision: Option<Decision>,
) -> Result<LearningResult, String> {
    tauri::async_runtime::spawn_blocking(move || finish(&app, target, &model, &message, decision))
        .await
        .map_err(|_| "Could not finish recording the learning outcome.".to_owned())?
}

fn note_matches(vault: &Vault, name: &str, expected: &[u8]) -> bool {
    if normalize_memory_name(name).as_deref() != Ok(name) {
        return false;
    }
    let Ok(Some(folder)) = open_memory_folder(&vault.root, false) else {
        return false;
    };
    let path = folder.join(format!("evr-{name}.md"));
    let Ok(Some(path)) = resolve_note_file(&folder, &path) else {
        return false;
    };
    let Ok(bytes) = read_memory_bytes(&path) else {
        return false;
    };
    let Ok((text, false)) = read_note_text(bytes.as_slice()) else {
        return false;
    };
    memory_fact(&text, name).is_some_and(|fact| evidence_key(&fact).as_slice() == expected)
}

fn history(db: &Connection, vault: &Vault) -> Result<Vec<LearningEntry>, String> {
    let mut statement = db
        .prepare(
            "SELECT created_ms, model, outcome, memory_kind, note_name, evidence_key
             FROM learning_history WHERE vault_scope = ?1 ORDER BY id DESC LIMIT 40",
        )
        .map_err(database_error)?;
    let rows = statement
        .query_map([vault.scope.as_slice()], |row| {
            let mut outcome = row.get::<_, String>(2)?;
            let name = row.get::<_, Option<String>>(4)?;
            let key = row.get::<_, Option<Vec<u8>>>(5)?;
            if outcome == "pending" {
                outcome = match (name.as_deref(), key.as_deref()) {
                    (Some(name), Some(key)) if note_matches(vault, name, key) => "saved",
                    _ => "unconfirmed",
                }
                .to_owned();
            }
            let path = if outcome == "saved" {
                name.map(|name| format!("{MEMORY_FOLDER}/evr-{name}.md"))
            } else {
                None
            };

            Ok(LearningEntry {
                created_ms: row.get(0)?,
                model: row.get(1)?,
                outcome,
                memory_kind: row.get(3)?,
                path,
            })
        })
        .map_err(database_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(database_error)
}

#[tauri::command]
pub(crate) async fn load_chat_learning(app: AppHandle) -> Result<LearningView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = open_database(&app)?;
        match selected_vault(&db)? {
            Some(vault) => Ok(LearningView {
                enabled: enabled_revision(&db, &vault.scope)?.is_some(),
                entries: history(&db, &vault)?,
                vault: Some(vault.selected_path),
            }),
            None => Ok(LearningView {
                vault: None,
                enabled: false,
                entries: Vec::new(),
            }),
        }
    })
    .await
    .map_err(|_| "Could not finish loading Learning history.".to_owned())?
}

#[tauri::command]
pub(crate) async fn set_chat_learning(
    app: AppHandle,
    expected_vault: String,
    enabled: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db = open_database(&app)?;
        let transaction = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        let vault = selected_vault(&transaction)?
            .filter(|vault| vault.selected_path == expected_vault)
            .ok_or_else(|| "The selected vault changed. Review the setting again.".to_owned())?;
        transaction
            .execute(
                "INSERT INTO learning_consent (vault_scope, enabled, revision) VALUES (?1, ?2, 1)
                 ON CONFLICT(vault_scope) DO UPDATE SET
                     enabled = excluded.enabled, revision = learning_consent.revision + 1",
                params![vault.scope.as_slice(), enabled],
            )
            .map_err(database_error)?;
        transaction.commit().map_err(database_error)
    })
    .await
    .map_err(|_| "Could not finish saving the automatic learning setting.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_learning_decision_accepts_only_the_supported_finished_result() {
        let valid = br#"{"choices":[{"finish_reason":"stop","message":{"content":"{\"decision\":\"remember_preference\"}"}}]}"#;
        let cut_short = br#"{"choices":[{"finish_reason":"length","message":{"content":"{\"decision\":\"remember_preference\"}"}}]}"#;
        let invented = br#"{"choices":[{"finish_reason":"stop","message":{"content":"{\"decision\":\"remember_workflow\",\"text\":\"invented\"}"}}]}"#;

        assert!(matches!(
            parse_decision(valid),
            Some(Decision::RememberPreference)
        ));
        assert!(parse_decision(cut_short).is_none());
        assert!(parse_decision(invented).is_none());
    }

    #[test]
    fn learning_filters_opt_outs_and_keeps_repeat_keys_stable() {
        assert!(eligible(
            "The first thing I look for in a reply is the conclusion."
        ));
        assert!(!eligible(
            "Do not save this. I prefer the conclusion first."
        ));
        assert_eq!(
            evidence_key("I prefer the conclusion first."),
            evidence_key("I prefer the conclusion first!")
        );
    }
}
