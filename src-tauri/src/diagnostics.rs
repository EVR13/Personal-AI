use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use tauri::AppHandle;

use crate::connection_settings::{ConnectionSettings, read_settings, settings_database_path};
use crate::lm_studio::detect_loaded_models;
use crate::memory::{GraphifyStatus, fingerprint, inspect_graphify_export};
use crate::obsidian_vault::selected_vault_path;

mod recurrence;

use recurrence::{GRAPHIFY_IMPROVEMENT, History, Improvement, MODEL_IMPROVEMENT, Observation};

#[derive(Default)]
pub(crate) struct DiagnosticHistory(tokio::sync::Mutex<History>);

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Area {
    Settings,
    LmStudio,
    Vault,
    Graphify,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Level {
    Ready,
    Info,
    Review,
}

#[derive(serde::Serialize)]
pub(crate) struct Finding {
    area: Area,
    level: Level,
    detail: String,
    suggestion: Option<&'static str>,
    improvement: Option<Improvement>,
    #[serde(skip)]
    observation: Option<Observation>,
}

impl Finding {
    fn new(
        area: Area,
        level: Level,
        detail: impl Into<String>,
        suggestion: Option<&'static str>,
    ) -> Self {
        Self {
            area,
            level,
            detail: detail.into(),
            suggestion,
            improvement: None,
            observation: None,
        }
    }
}

struct LocalChecks {
    findings: Vec<Finding>,
    connection: Option<ConnectionSettings>,
    graphify_scope: Option<[u8; 32]>,
}

fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    connection.busy_timeout(Duration::from_secs(1))?;
    Ok(connection)
}

fn unavailable_settings() -> LocalChecks {
    LocalChecks {
        findings: vec![Finding::new(
            Area::Settings,
            Level::Review,
            "EVR could not open its saved settings for review.",
            Some(
                "Restart EVR and run diagnostics again. If this persists, check your settings backup before attempting recovery.",
            ),
        )],
        connection: None,
        graphify_scope: None,
    }
}

fn check_local_settings(path: &Path) -> LocalChecks {
    let Ok(database) = open_read_only(path) else {
        return unavailable_settings();
    };

    let mut findings = vec![Finding::new(
        Area::Settings,
        Level::Ready,
        "The settings database opened for read-only review.",
        None,
    )];

    let connection = read_settings(&database).ok();
    if connection.is_none() {
        findings.push(Finding::new(
            Area::LmStudio,
            Level::Review,
            "EVR could not read its saved LM Studio connection.",
            Some("Review the port and model ID in LM Studio settings."),
        ));
    }

    let selected_vault = selected_vault_path(&database);
    let graphify_scope = selected_vault
        .as_ref()
        .ok()
        .and_then(|vault| vault.as_deref())
        .map(|path| fingerprint(&[path.as_bytes()]));

    match selected_vault {
        Ok(Some(vault)) => {
            let path = Path::new(&vault);
            if path.is_dir() {
                findings.push(Finding::new(
                    Area::Vault,
                    Level::Ready,
                    "The selected vault folder is available.",
                    None,
                ));
                findings.push(graphify_finding(inspect_graphify_export(path)));
            } else {
                findings.push(Finding::new(
                    Area::Vault,
                    Level::Review,
                    "The selected vault folder is unavailable. EVR could not check its graph.",
                    Some("Check whether the vault moved or the drive is disconnected. Choose the vault again if its location changed."),
                ));
            }
        }
        Ok(None) => findings.push(Finding::new(
            Area::Vault,
            Level::Info,
            "No Obsidian vault is selected.",
            Some("Choose a vault if you want EVR to use saved memories and Graphify."),
        )),
        Err(_) => findings.push(Finding::new(
            Area::Vault,
            Level::Review,
            "EVR could not read its saved vault selection.",
            Some("Review the Obsidian vault settings."),
        )),
    }

    LocalChecks {
        findings,
        connection,
        graphify_scope,
    }
}

fn model_finding(saved_id: &str, loaded: Result<Vec<String>, String>) -> Finding {
    let (level, detail, suggestion, observation): (_, String, _, _) = match loaded {
        Ok(ids) if ids.iter().any(|id| id == saved_id) => (
            Level::Ready,
            "LM Studio lists the saved chat model as loaded.".into(),
            None,
            Some(Observation::Healthy),
        ),
        Ok(ids) if ids.is_empty() => (
            Level::Review,
            "LM Studio responded. It has no loaded chat models.".into(),
            Some("Load a chat model in LM Studio, then use Detect loaded models in EVR."),
            Some(Observation::Issue),
        ),
        Ok(_) => (
            Level::Review,
            "LM Studio is reachable, but the saved chat model is absent from its loaded model list.".into(),
            Some("Load the saved model or use Detect loaded models to review the available choices."),
            Some(Observation::Issue),
        ),
        Err(detail) => (
            Level::Review,
            detail,
            Some("Review the saved LM Studio connection and run diagnostics again."),
            None,
        ),
    };

    let mut finding = Finding::new(Area::LmStudio, level, detail, suggestion);
    finding.observation = observation;
    finding
}

fn graphify_finding(status: GraphifyStatus) -> Finding {
    let observation = match &status {
        GraphifyStatus::Readable {
            rebuild_recommended: true,
            ..
        } => Some(Observation::Issue),
        GraphifyStatus::Readable {
            newer_notes: Some(0),
            missing_notes: Some(0),
            ..
        } => Some(Observation::Healthy),
        _ => None,
    };

    let (level, detail, suggestion): (_, String, _) = match status {
        GraphifyStatus::Missing => (
            Level::Info,
            "The selected vault has no Graphify export yet.".into(),
            Some(
                "If you want relationship recall, save approved memories and use Rebuild Graphify export.",
            ),
        ),
        GraphifyStatus::Unavailable => (
            Level::Review,
            "EVR could not open the Graphify export location.".into(),
            Some("Check access to the vault’s EVR Memory folder and the graphify-out folder."),
        ),
        GraphifyStatus::Invalid => (
            Level::Review,
            "EVR could read the export file, but its format was invalid.".into(),
            Some("Prepare a fresh Graphify export and review it before applying."),
        ),
        GraphifyStatus::TooLarge => (
            Level::Review,
            "The Graphify export exceeds EVR’s 1 MiB limit.".into(),
            Some("Review the export size and the notes included before trying another rebuild."),
        ),
        GraphifyStatus::Readable {
            rebuild_recommended: true,
            ..
        } => (
            Level::Review,
            "Enough approved memories have changed for EVR to recommend a rebuild.".into(),
            Some("Review the rebuild controls to refresh Graphify’s relationships."),
        ),
        GraphifyStatus::Readable {
            newer_notes: None, ..
        } => (
            Level::Review,
            "The export is readable. EVR could not verify memory freshness.".into(),
            Some("Refresh the Memory list and check whether EVR reports unreadable notes."),
        ),
        GraphifyStatus::Readable {
            nodes,
            links,
            newer_notes: Some(newer),
            missing_notes: Some(missing),
            ..
        } if newer + missing > 0 => (
            Level::Info,
            format!(
                "The export has {nodes} nodes and {links} links. {} saved memories differ from the export. EVR has no rebuild recommendation right now.",
                newer + missing
            ),
            None,
        ),
        GraphifyStatus::Readable {
            nodes, links: 0, ..
        } => (
            Level::Info,
            format!("The export has {nodes} nodes and zero links."),
            Some(
                "If you expected relationship recall, review whether the approved notes describe related facts.",
            ),
        ),
        GraphifyStatus::Readable { nodes, links, .. } => (
            Level::Ready,
            format!("The export is readable with {nodes} nodes and {links} links."),
            None,
        ),
    };

    let mut finding = Finding::new(Area::Graphify, level, detail, suggestion);
    finding.observation = observation;
    finding
}

#[tauri::command]
pub(crate) async fn run_diagnostics(
    app: AppHandle,
    state: tauri::State<'_, DiagnosticHistory>,
) -> Result<Vec<Finding>, String> {
    // Keep separate diagnostic runs from recording observations out of order.
    let mut history = state
        .0
        .try_lock()
        .map_err(|_| "A diagnostic check is still running. Try again in a moment.".to_owned())?;

    let LocalChecks {
        mut findings,
        connection,
        graphify_scope,
    } = tauri::async_runtime::spawn_blocking(move || match settings_database_path(&app) {
        Ok(path) => check_local_settings(&path),
        Err(_) => unavailable_settings(),
    })
    .await
    .map_err(|_| "Could not finish the local diagnostics.".to_owned())?;

    let model_scope = connection
        .as_ref()
        .map(|settings| fingerprint(&[&settings.port.to_le_bytes(), settings.model.as_bytes()]));

    if let Some(settings) = connection {
        let loaded = detect_loaded_models(settings.port).await;
        findings.insert(1, model_finding(&settings.model, loaded));
    }

    history.model.select(model_scope);
    history.graphify.select(graphify_scope);

    for finding in &mut findings {
        finding.improvement = match &finding.area {
            Area::LmStudio if history.model.observe(finding.observation) => Some(MODEL_IMPROVEMENT),
            Area::Graphify if history.graphify.observe(finding.observation) => {
                Some(GRAPHIFY_IMPROVEMENT)
            }
            _ => None,
        };
    }

    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_reader_never_creates_or_migrates_the_database() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.sqlite3");

        assert!(open_read_only(&path).is_err());
        assert!(!path.exists());

        {
            let fixture = Connection::open(&path).unwrap();
            fixture.execute_batch("PRAGMA user_version = 2;").unwrap();
        }

        let before = std::fs::read(&path).unwrap();
        {
            let reader = open_read_only(&path).unwrap();
            let version: i32 = reader
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            assert_eq!(version, 2);
            assert!(
                reader
                    .execute_batch("CREATE TABLE should_fail (id INTEGER);")
                    .is_err()
            );
        }

        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn diagnostics_distinguishes_a_loaded_model_from_a_missing_model() {
        let ready = model_finding("saved-model", Ok(vec!["saved-model".into()]));
        assert_eq!(ready.level, Level::Ready);
        assert!(ready.suggestion.is_none());

        let missing = model_finding("saved-model", Ok(vec!["other-model".into()]));
        assert_eq!(missing.level, Level::Review);
        assert!(missing.suggestion.is_some());
        assert!(!missing.detail.contains("other-model"));

        assert_eq!(ready.observation, Some(Observation::Healthy));
        assert_eq!(missing.observation, Some(Observation::Issue));

        let failed = model_finding("saved-model", Err("Could not connect.".into()));
        assert_eq!(failed.level, Level::Review);
        assert_eq!(failed.observation, None);
    }
}
