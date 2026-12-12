use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::TransactionBehavior;
use sha2::{Digest, Sha256};
use tauri::AppHandle;
use tempfile::{Builder, NamedTempFile};

use crate::connection_settings::{database_error, open_database};
use crate::graphify::{GraphReadError, GraphSummary, graph_summary, linked_memory};
use crate::memory_recall::{MemoryQuery, MemoryReference, fit_context};
use crate::obsidian_vault::{load_obsidian_vault, selected_vault_path};
use crate::vault_note::{MAX_NOTE_BYTES, read_note_text};
pub(crate) mod chat_learning;
pub(crate) mod graph_workspace;
pub(crate) mod graphify_notifications;
pub(crate) mod graphify_rebuild;

const MEMORY_FOLDER: &str = "EVR Memory";
const ARCHIVE_FOLDER: &str = "Archive";
const MEMORY_MARKER: &str = "<!-- evr-memory:v1 -->";
const MAX_NAME_LENGTH: usize = 48;
const MAX_FACT_LENGTH: usize = 600;

#[tauri::command]
pub async fn remember_fact(
    app: AppHandle,
    name: String,
    fact: String,
    expected_vault: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        with_selected_vault(&app, |vault| {
            save_to_reviewed_vault(vault, expected_vault.as_deref(), &name, &fact)
        })
    })
    .await
    .map_err(|_| "Could not finish saving the memory.".to_owned())?
}

fn save_to_reviewed_vault(
    vault: &Path,
    expected_vault: Option<&str>,
    name: &str,
    fact: &str,
) -> Result<String, String> {
    if expected_vault.is_some_and(|expected| vault.as_os_str() != Path::new(expected).as_os_str()) {
        return Err("The selected vault changed. Review the destination before saving.".to_owned());
    }

    save_memory(vault, name, fact)
}

#[tauri::command]
pub async fn correct_memory(
    app: AppHandle,
    name: String,
    expected_version: [u8; 32],
    fact: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        with_selected_vault(&app, |vault| {
            correct_saved_memory(vault, &name, &expected_version, &fact)
        })
    })
    .await
    .map_err(|_| "Could not finish correcting the memory.".to_owned())?
}

#[tauri::command]
pub async fn forget_memory(
    app: AppHandle,
    name: String,
    expected_version: [u8; 32],
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        with_selected_vault(&app, |vault| {
            archive_saved_memory(vault, &name, &expected_version)
        })
    })
    .await
    .map_err(|_| "Could not finish forgetting the memory.".to_owned())?
}

fn with_selected_vault<T>(
    app: &AppHandle,
    action: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    let mut connection = open_database(app)?;
    // Hold the vault binding while EVR finishes this file operation.
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let vault = selected_vault_path(&transaction)?
        .ok_or_else(|| "Choose an Obsidian vault in Settings first.".to_owned())?;
    let result = action(Path::new(&vault));
    drop(transaction);
    result
}

fn normalize_memory_name(name: &str) -> Result<String, String> {
    let name = name.trim().to_ascii_lowercase();
    if name.len() > MAX_NAME_LENGTH
        || name.split('-').any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
    {
        return Err("Use up to 48 letters, numbers, and single hyphens for the name.".to_owned());
    }
    Ok(name)
}

fn validate_fact(fact: &str) -> Result<&str, String> {
    let fact = fact.trim();
    if fact.is_empty() || fact.encode_utf16().count() > MAX_FACT_LENGTH {
        return Err("Enter a fact between 1 and 600 characters.".to_owned());
    }
    if fact
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err("Remove the control characters from the fact and try again.".to_owned());
    }
    Ok(fact)
}

fn stage_note(folder: &Path, name: &str, fact: &str) -> Result<NamedTempFile, String> {
    let mut draft = NamedTempFile::new_in(folder)
        .map_err(|error| format!("Could not prepare a memory note. {error}"))?;
    writeln!(draft, "{MEMORY_MARKER}\n# {name}\n\n{fact}")
        .map_err(|error| format!("Could not write the memory note. {error}"))?;
    draft
        .as_file()
        .sync_all()
        .map_err(|error| format!("Could not finish writing the memory note. {error}"))?;
    Ok(draft)
}

fn save_memory(vault: &Path, name: &str, fact: &str) -> Result<String, String> {
    let name = normalize_memory_name(name)?;
    let fact = validate_fact(fact)?;
    let folder = required_memory_folder(vault, true)?;
    let filename = format!("evr-{name}.md");
    let destination = folder.join(&filename);

    stage_note(&folder, &name, fact)?
        .persist_noclobber(&destination)
        .map_err(|error| {
            if error.error.kind() == ErrorKind::AlreadyExists {
                "A note with that name already exists. Choose a different name.".to_owned()
            } else {
                format!("Could not save the memory note. {}", error.error)
            }
        })?;

    Ok(format!("{MEMORY_FOLDER}/{filename}"))
}

fn correct_saved_memory(
    vault: &Path,
    name: &str,
    expected_version: &[u8; 32],
    fact: &str,
) -> Result<(), String> {
    let name = normalize_memory_name(name)?;
    let fact = validate_fact(fact)?;
    let folder = required_memory_folder(vault, false)?;
    let draft = stage_note(&folder, &name, fact)?;
    let source = reviewed_note_path(&folder, &name, expected_version)?;

    draft
        .persist(source)
        .map_err(|error| format!("Could not replace the memory note. {}", error.error))?;
    Ok(())
}

fn archive_saved_memory(
    vault: &Path,
    name: &str,
    expected_version: &[u8; 32],
) -> Result<String, String> {
    let name = normalize_memory_name(name)?;
    let folder = required_memory_folder(vault, false)?;
    let archive = open_child_folder(&folder, ARCHIVE_FOLDER, true)?
        .ok_or_else(|| "The memory archive is unavailable.".to_owned())?;
    let slot = Builder::new()
        .prefix("entry-")
        .tempdir_in(archive)
        .map_err(|error| format!("Could not prepare the memory archive. {error}"))?;
    let slot_name = slot
        .path()
        .file_name()
        .ok_or_else(|| "Could not identify the memory archive entry.".to_owned())?
        .to_string_lossy()
        .into_owned();
    let filename = format!("evr-{name}.md.bak");
    let source = reviewed_note_path(&folder, &name, expected_version)?;

    // Keep the directory before moving the only copy into it.
    let slot = slot.keep();
    if let Err(error) = fs::rename(source, slot.join(&filename)) {
        let _ = fs::remove_dir(&slot);
        return Err(format!("Could not archive the memory. {error}"));
    }

    Ok(format!(
        "{MEMORY_FOLDER}/{ARCHIVE_FOLDER}/{slot_name}/{filename}"
    ))
}

fn required_memory_folder(vault: &Path, create: bool) -> Result<PathBuf, String> {
    open_memory_folder(vault, create)?
        .ok_or_else(|| "The EVR Memory folder is unavailable.".to_owned())
}

fn open_memory_folder(vault: &Path, create: bool) -> Result<Option<PathBuf>, String> {
    let root = fs::canonicalize(vault)
        .map_err(|_| "The selected vault is unavailable. Check Settings.".to_owned())?;
    if !root.is_dir() {
        return Err("The selected vault is unavailable. Check Settings.".to_owned());
    }

    open_child_folder(&root, MEMORY_FOLDER, create)
}

fn open_child_folder(parent: &Path, name: &str, create: bool) -> Result<Option<PathBuf>, String> {
    let folder = parent.join(name);
    if create {
        match fs::create_dir(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Could not create {name}. {error}")),
        }
    }

    let metadata = match fs::symlink_metadata(&folder) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound && !create => return Ok(None),
        Err(error) => return Err(format!("Could not inspect {name}. {error}")),
    };
    if !metadata.is_dir() || is_redirected(&metadata) {
        return Err(format!("{name} must be a regular folder inside the vault."));
    }

    let resolved =
        fs::canonicalize(&folder).map_err(|error| format!("Could not locate {name}. {error}"))?;
    if resolved.parent() != Some(parent) {
        return Err(format!("{name} must stay inside its expected folder."));
    }

    Ok(Some(resolved))
}

fn resolve_note_file(folder: &Path, path: &Path) -> Result<Option<PathBuf>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect the memory note. {error}"))?;
    if !metadata.is_file() || is_redirected(&metadata) {
        return Ok(None);
    }

    let resolved = fs::canonicalize(path)
        .map_err(|error| format!("Could not locate the memory note. {error}"))?;
    Ok((resolved.parent() == Some(folder)).then_some(resolved))
}

fn read_memory_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| {
            file.take((MAX_NOTE_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("Could not read the memory note. {error}"))?;
    Ok(bytes)
}

fn memory_fact(text: &str, name: &str) -> Option<String> {
    let expected_title = format!("# {name}");
    let mut lines = text.lines();
    if lines.next() != Some(MEMORY_MARKER)
        || lines.next() != Some(expected_title.as_str())
        || lines.next() != Some("")
    {
        return None;
    }
    Some(lines.collect::<Vec<_>>().join("\n"))
}

pub(crate) fn fingerprint(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(*part);
    }
    let mut result = [0; 32];
    result.copy_from_slice(&hasher.finalize());
    result
}

fn vault_scope(folder: &Path) -> [u8; 32] {
    fingerprint(&[folder.as_os_str().as_encoded_bytes()])
}

fn reviewed_note_path(
    folder: &Path,
    name: &str,
    expected_version: &[u8; 32],
) -> Result<PathBuf, String> {
    let path = folder.join(format!("evr-{name}.md"));
    let resolved = resolve_note_file(folder, &path)?
        .ok_or_else(|| "The selected file is outside the managed memory list.".to_owned())?;
    let bytes = read_memory_bytes(&resolved)?;
    let scope = vault_scope(folder);
    if bytes.len() > MAX_NOTE_BYTES || fingerprint(&[&scope, &bytes]) != *expected_version {
        return Err("The memory changed on disk. Review the latest note and try again.".to_owned());
    }

    let (text, _) = read_note_text(bytes.as_slice())?;
    if memory_fact(&text, name).is_none() {
        return Err("This file does not match EVR’s saved memory format.".to_owned());
    }

    Ok(resolved)
}

#[derive(serde::Serialize)]
struct SavedMemory {
    name: String,
    path: String,
    fact: String,
    truncated: bool,
    scope: [u8; 32],
    version: Option<[u8; 32]>,
}

#[derive(Default, serde::Serialize)]
pub struct MemoryCatalog {
    notes: Vec<SavedMemory>,
    unreadable: usize,
}

#[tauri::command]
pub async fn list_memories(app: AppHandle) -> Result<Option<MemoryCatalog>, String> {
    let Some(vault) = load_obsidian_vault(app).await? else {
        return Ok(None);
    };

    tauri::async_runtime::spawn_blocking(move || list_saved_memories(Path::new(&vault)))
        .await
        .map_err(|_| "Could not finish reading saved memories.".to_owned())?
        .map(Some)
}

pub(crate) async fn recall_memories(
    app: AppHandle,
    message: &str,
) -> Result<Vec<MemoryReference>, String> {
    let Some(query) = MemoryQuery::from_message(message) else {
        return Ok(Vec::new());
    };
    let Some(vault) = load_obsidian_vault(app.clone()).await? else {
        return Ok(Vec::new());
    };

    let scan_vault = vault.clone();
    let recalled = tauri::async_runtime::spawn_blocking(move || {
        relevant_memories(Path::new(&scan_vault), &query)
    })
    .await
    .map_err(|_| "Could not finish searching saved memories.".to_owned())??;

    if !recalled.is_empty() && load_obsidian_vault(app).await?.as_deref() != Some(vault.as_str()) {
        return Ok(Vec::new());
    }

    Ok(recalled)
}

fn relevant_memories(vault: &Path, query: &MemoryQuery) -> Result<Vec<MemoryReference>, String> {
    let catalog = list_saved_memories(vault)?;
    let candidates: Vec<_> = catalog
        .notes
        .into_iter()
        .filter(|note| !note.truncated && validate_fact(&note.fact).is_ok())
        .map(|note| MemoryReference {
            name: note.name,
            path: note.path,
            fact: note.fact,
            via_graphify: None,
        })
        .collect();

    let selected = query.select(candidates.iter().cloned());
    if let [seed] = selected.as_slice() {
        if let Some(neighbor) = graphify_neighbor(vault, seed, &candidates) {
            return Ok(fit_context([seed.clone(), neighbor]));
        }
    }

    Ok(selected)
}

fn open_graphify_export(vault: &Path) -> Result<Option<(PathBuf, fs::File)>, String> {
    let Some(folder) = open_memory_folder(vault, false)? else {
        return Ok(None);
    };
    let Some(output) = open_child_folder(&folder, "graphify-out", false)? else {
        return Ok(None);
    };

    let path = output.join("graph.json");
    if let Err(error) = fs::symlink_metadata(&path) {
        return if error.kind() == ErrorKind::NotFound {
            Ok(None)
        } else {
            Err("Could not inspect the Graphify export.".to_owned())
        };
    }

    let resolved = resolve_note_file(&output, &path)?
        .ok_or_else(|| "The Graphify export must be a regular file in graphify-out.".to_owned())?;
    let file =
        fs::File::open(resolved).map_err(|_| "Could not open the Graphify export.".to_owned())?;

    Ok(Some((folder, file)))
}

fn graphify_note_modified(folder: &Path, relative_path: &str) -> Option<SystemTime> {
    let (_, filename) = relative_path.rsplit_once('/')?;
    let path = resolve_note_file(folder, &folder.join(filename))
        .ok()
        .flatten()?;
    fs::metadata(path).ok()?.modified().ok()
}

fn graphify_neighbor(
    vault: &Path,
    seed: &MemoryReference,
    candidates: &[MemoryReference],
) -> Option<MemoryReference> {
    let (folder, file) = open_graphify_export(vault).ok().flatten()?;
    let graph_time = file.metadata().ok()?.modified().ok()?;
    let neighbor = linked_memory(file, &folder, seed, candidates)?;

    for note in [seed, &neighbor] {
        if graphify_note_modified(&folder, &note.path)? > graph_time {
            return None;
        }
    }

    Some(neighbor)
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum GraphifyStatus {
    Missing,
    Unavailable,
    Invalid,
    TooLarge,
    Readable {
        nodes: usize,
        links: usize,
        modified_ms: Option<u64>,
        newer_notes: Option<usize>,
        missing_notes: Option<usize>,
        rebuild_recommended: bool,
    },
}

#[derive(serde::Serialize)]
pub(crate) struct GraphifyReport {
    vault: String,
    #[serde(flatten)]
    status: GraphifyStatus,
}

struct GraphifyFreshness {
    newer_notes: usize,
    missing_notes: usize,
    active_notes: usize,
}

impl GraphifyFreshness {
    fn recommends_rebuild(&self) -> bool {
        self.active_notes > 0 && self.newer_notes + self.missing_notes >= 2
    }
}

fn graphify_freshness(
    vault: &Path,
    folder: &Path,
    graph_time: SystemTime,
    graph: &GraphSummary,
) -> Option<GraphifyFreshness> {
    let catalog = list_saved_memories(vault).ok()?;
    if catalog.unreadable > 0 {
        return None;
    }

    let mut active = std::collections::HashSet::new();
    let mut newer_notes = 0;

    for note in &catalog.notes {
        if note.truncated || validate_fact(&note.fact).is_err() {
            continue;
        }

        let (_, filename) = note.path.rsplit_once('/')?;
        let note_time = graphify_note_modified(folder, &note.path)?;
        active.insert(filename.to_owned());
        newer_notes += usize::from(note_time > graph_time);
    }

    let missing_notes = graph
        .source_filenames
        .difference(&active)
        .filter(|filename| {
            filename
                .strip_prefix("evr-")
                .and_then(|name| name.strip_suffix(".md"))
                .is_some_and(|name| normalize_memory_name(name).as_deref() == Ok(name))
        })
        .count();

    Some(GraphifyFreshness {
        newer_notes,
        missing_notes,
        active_notes: active.len(),
    })
}

pub(crate) fn inspect_graphify_export(vault: &Path) -> GraphifyStatus {
    let (folder, file) = match open_graphify_export(vault) {
        Ok(Some(export)) => export,
        Ok(None) => return GraphifyStatus::Missing,
        Err(_) => return GraphifyStatus::Unavailable,
    };

    let graph_time = file
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok();
    let graph = match graph_summary(file, &folder) {
        Ok(graph) => graph,
        Err(GraphReadError::Unreadable) => return GraphifyStatus::Unavailable,
        Err(GraphReadError::Invalid) => return GraphifyStatus::Invalid,
        Err(GraphReadError::TooLarge) => return GraphifyStatus::TooLarge,
    };
    let freshness = graph_time.and_then(|time| graphify_freshness(vault, &folder, time, &graph));

    GraphifyStatus::Readable {
        nodes: graph.nodes,
        links: graph.links,
        modified_ms: graph_time
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok()),
        newer_notes: freshness.as_ref().map(|result| result.newer_notes),
        missing_notes: freshness.as_ref().map(|result| result.missing_notes),
        rebuild_recommended: freshness.is_some_and(|result| result.recommends_rebuild()),
    }
}

#[tauri::command]
pub(crate) async fn load_graphify_status(app: AppHandle) -> Result<Option<GraphifyReport>, String> {
    let Some(vault) = load_obsidian_vault(app).await? else {
        return Ok(None);
    };

    tauri::async_runtime::spawn_blocking(move || {
        let status = inspect_graphify_export(Path::new(&vault));
        Some(GraphifyReport { vault, status })
    })
    .await
    .map_err(|_| "Could not finish checking the Graphify export.".to_owned())
}

fn list_saved_memories(vault: &Path) -> Result<MemoryCatalog, String> {
    let mut catalog = MemoryCatalog::default();
    let Some(folder) = open_memory_folder(vault, false)? else {
        return Ok(catalog);
    };
    let scope = vault_scope(&folder);

    let entries = fs::read_dir(&folder)
        .map_err(|error| format!("Could not list the EVR Memory folder. {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not list a memory file. {error}"))?;
        let filename = entry.file_name();
        let Some(filename) = filename.to_str() else {
            continue;
        };
        let Some(name) = filename
            .strip_prefix("evr-")
            .and_then(|name| name.strip_suffix(".md"))
        else {
            continue;
        };
        if normalize_memory_name(name).as_deref() != Ok(name) {
            continue;
        }

        let path = match resolve_note_file(&folder, &entry.path()) {
            Ok(Some(path)) => path,
            Ok(None) => continue,
            Err(_) => {
                catalog.unreadable += 1;
                continue;
            }
        };
        let Ok(bytes) = read_memory_bytes(&path) else {
            catalog.unreadable += 1;
            continue;
        };
        let Ok((text, truncated)) = read_note_text(bytes.as_slice()) else {
            catalog.unreadable += 1;
            continue;
        };
        let Some(fact) = memory_fact(&text, name) else {
            continue;
        };

        catalog.notes.push(SavedMemory {
            name: name.to_owned(),
            path: format!("{MEMORY_FOLDER}/{filename}"),
            fact,
            truncated,
            scope,
            version: (!truncated).then(|| fingerprint(&[&scope, &bytes])),
        });
    }

    catalog
        .notes
        .sort_by(|left, right| left.name.cmp(&right.name));
    Ok(catalog)
}

fn is_redirected(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }

    metadata.file_type().is_symlink()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphify_status_distinguishes_missing_invalid_and_oversized_exports() {
        let vault = tempfile::tempdir().unwrap();
        let folder = vault.path().join(MEMORY_FOLDER);
        let output = folder.join("graphify-out");

        assert_eq!(
            inspect_graphify_export(vault.path()),
            GraphifyStatus::Missing
        );
        assert!(!folder.exists());

        fs::create_dir_all(&output).unwrap();
        let export = output.join("graph.json");
        fs::write(&export, b"{broken").unwrap();
        assert_eq!(
            inspect_graphify_export(vault.path()),
            GraphifyStatus::Invalid
        );

        fs::write(&export, vec![b' '; 1024 * 1024 + 1]).unwrap();
        assert_eq!(
            inspect_graphify_export(vault.path()),
            GraphifyStatus::TooLarge
        );
    }

    #[test]
    fn graphify_status_reports_counts_and_newer_notes() {
        use std::time::Duration;

        let vault = tempfile::tempdir().unwrap();
        save_memory(vault.path(), "pilot", "The pilot uses a Cedar Beacon.").unwrap();

        let folder = vault.path().join(MEMORY_FOLDER);
        let output = folder.join("graphify-out");
        fs::create_dir(&output).unwrap();

        let export = output.join("graph.json");
        fs::write(
            &export,
            concat!(
                "\u{feff}",
                r#"{"nodes":[{"id":1,"source_file":"evr-pilot.md"}],"edges":[]}"#
            ),
        )
        .unwrap();

        let export_time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        fs::File::options()
            .write(true)
            .open(&export)
            .unwrap()
            .set_modified(export_time)
            .unwrap();

        let note = fs::File::options()
            .write(true)
            .open(folder.join("evr-pilot.md"))
            .unwrap();
        note.set_modified(export_time - Duration::from_secs(60))
            .unwrap();

        assert_eq!(
            inspect_graphify_export(vault.path()),
            GraphifyStatus::Readable {
                nodes: 1,
                links: 0,
                modified_ms: Some(1_700_000_000_000),
                newer_notes: Some(0),
                missing_notes: Some(0),
                rebuild_recommended: false,
            }
        );

        note.set_modified(export_time + Duration::from_secs(60))
            .unwrap();
        assert!(matches!(
            inspect_graphify_export(vault.path()),
            GraphifyStatus::Readable {
                newer_notes: Some(1),
                ..
            }
        ));
    }

    #[test]
    fn graphify_recommends_rebuild_for_one_newer_and_one_forgotten_memory() {
        let vault = tempfile::tempdir().unwrap();
        save_memory(vault.path(), "pilot", "The pilot uses a Cedar Beacon.").unwrap();
        save_memory(vault.path(), "checklist", "The checklist is ready.").unwrap();

        let catalog = list_saved_memories(vault.path()).unwrap();
        let checklist = catalog
            .notes
            .iter()
            .find(|note| note.name == "checklist")
            .unwrap();
        archive_saved_memory(vault.path(), "checklist", &checklist.version.unwrap()).unwrap();

        let output = vault.path().join(MEMORY_FOLDER).join("graphify-out");
        fs::create_dir(&output).unwrap();
        let export = output.join("graph.json");
        fs::write(
            &export,
            r#"{
                "nodes": [
                    {"id": 1, "source_file": "evr-pilot.md"},
                    {"id": 2, "source_file": "evr-checklist.md"},
                    {"id": 3, "source_file": "EVR Memory/evr-checklist.md"},
                    {"id": 4, "source_file": "Archive/evr-other.md"}
                ],
                "links": []
            }"#,
        )
        .unwrap();
        fs::File::options()
            .write(true)
            .open(export)
            .unwrap()
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
            .unwrap();

        assert!(matches!(
            inspect_graphify_export(vault.path()),
            GraphifyStatus::Readable {
                newer_notes: Some(1),
                missing_notes: Some(1),
                rebuild_recommended: true,
                ..
            }
        ));
    }

    #[test]
    fn graphify_adds_one_linked_approved_fact_and_skips_it_after_forget() {
        let vault = tempfile::tempdir().unwrap();
        save_memory(
            vault.path(),
            "pilot",
            "The Copper Finch pilot belongs to the Cedar team.",
        )
        .unwrap();
        save_memory(
            vault.path(),
            "cedar-milestone",
            "The Cedar team's milestone is Silver Pine.",
        )
        .unwrap();
        save_memory(vault.path(), "other", "The billing tool is Excel.").unwrap();

        let root = vault.path().join(MEMORY_FOLDER);
        let output = root.join("graphify-out");
        fs::create_dir(&output).unwrap();
        fs::write(
            output.join("graph.json"),
            r#"{
              "nodes":[
                {"id":"pilot","source_file":"evr-pilot.md"},
                {"id":"cedar","source_file":"evr-cedar-milestone.md"},
                {"id":"foreign","source_file":"other-folder/evr-other.md"}
              ],
              "links":[
                {"source":"pilot","target":"foreign","relation":"references","confidence":"EXTRACTED"},
                {"source":"pilot","target":"cedar","relation":"references","confidence":"INFERRED"}
              ]
            }"#,
        )
        .unwrap();

        let query = MemoryQuery::from_message("Who owns the Copper Finch pilot?").unwrap();
        let selected = relevant_memories(vault.path(), &query).unwrap();
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].name, "pilot");
        assert_eq!(selected[1].name, "cedar-milestone");
        assert!(selected[1].via_graphify.is_some());

        let catalog = list_saved_memories(vault.path()).unwrap();
        let note = catalog
            .notes
            .iter()
            .find(|note| note.name == "cedar-milestone")
            .unwrap();
        archive_saved_memory(vault.path(), &note.name, &note.version.unwrap()).unwrap();

        let selected = relevant_memories(vault.path(), &query).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "pilot");
    }

    #[test]
    fn automatic_recall_reads_corrections_and_skips_forgotten_memories() {
        let vault = tempfile::tempdir().unwrap();
        save_memory(
            vault.path(),
            "test-project",
            "The test project is called Copper Finch.",
        )
        .unwrap();
        save_memory(
            vault.path(),
            "spare-project",
            "The test project used to be called Blue Heron.",
        )
        .unwrap();

        let catalog = list_saved_memories(vault.path()).unwrap();
        let version = |name: &str| {
            catalog
                .notes
                .iter()
                .find(|note| note.name == name)
                .unwrap()
                .version
                .unwrap()
        };

        correct_saved_memory(
            vault.path(),
            "test-project",
            &version("test-project"),
            "The test project is called Silver Pine.",
        )
        .unwrap();
        archive_saved_memory(vault.path(), "spare-project", &version("spare-project")).unwrap();

        let query = MemoryQuery::from_message("What is the name of my test project?").unwrap();
        let recalled = relevant_memories(vault.path(), &query).unwrap();

        assert_eq!(recalled.len(), 1);
        assert_eq!(recalled[0].path, "EVR Memory/evr-test-project.md");
        assert_eq!(recalled[0].fact, "The test project is called Silver Pine.");
    }

    #[test]
    fn a_reviewed_save_refuses_a_different_vault() {
        let reviewed = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let expected = reviewed.path().to_str().unwrap();

        assert!(
            save_to_reviewed_vault(other.path(), Some(expected), "editor", "I use VS Code.")
                .is_err()
        );
        assert!(!other.path().join(MEMORY_FOLDER).exists());

        let saved =
            save_to_reviewed_vault(reviewed.path(), Some(expected), "editor", "I use VS Code.")
                .unwrap();
        assert!(reviewed.path().join(saved).is_file());
    }

    #[test]
    fn corrects_the_reviewed_fact_at_the_same_path() {
        let vault = tempfile::tempdir().unwrap();
        let path = save_memory(vault.path(), "project", "Old fact.").unwrap();
        let old = list_saved_memories(vault.path()).unwrap();
        let version = old.notes[0].version.unwrap();

        correct_saved_memory(vault.path(), "project", &version, "New fact.").unwrap();

        let updated = list_saved_memories(vault.path()).unwrap();
        assert_eq!(updated.notes[0].path, path);
        assert_eq!(updated.notes[0].fact, "New fact.");
        assert_ne!(updated.notes[0].version, Some(version));
    }

    #[test]
    fn stale_or_other_vault_versions_cannot_change_a_note() {
        let vault = tempfile::tempdir().unwrap();
        let other_vault = tempfile::tempdir().unwrap();
        let path = save_memory(vault.path(), "project", "Original.").unwrap();
        save_memory(other_vault.path(), "project", "Original.").unwrap();
        let version = list_saved_memories(vault.path()).unwrap().notes[0]
            .version
            .unwrap();

        assert!(
            correct_saved_memory(other_vault.path(), "project", &version, "Wrong vault.").is_err()
        );

        let original = vault.path().join(path);
        let edited = format!("{MEMORY_MARKER}\r\n# project\r\n\r\nEdited in Obsidian.\r\n");
        fs::write(&original, &edited).unwrap();

        assert!(correct_saved_memory(vault.path(), "project", &version, "Stale edit.").is_err());
        assert!(archive_saved_memory(vault.path(), "project", &version).is_err());
        assert_eq!(fs::read_to_string(original).unwrap(), edited);
    }

    #[test]
    fn forget_moves_the_original_bytes_into_the_recovery_folder() {
        let vault = tempfile::tempdir().unwrap();
        let path = save_memory(vault.path(), "project", "Original.").unwrap();
        let source = vault.path().join(path);
        let original = fs::read(&source).unwrap();
        let version = list_saved_memories(vault.path()).unwrap().notes[0]
            .version
            .unwrap();

        let archive = archive_saved_memory(vault.path(), "project", &version).unwrap();

        assert!(archive.starts_with("EVR Memory/Archive/"));
        assert!(archive.ends_with("/evr-project.md.bak"));
        assert!(!source.exists());
        assert_eq!(fs::read(vault.path().join(archive)).unwrap(), original);
        assert!(list_saved_memories(vault.path()).unwrap().notes.is_empty());
    }

    #[test]
    fn an_invalid_archive_location_leaves_the_note_intact() {
        let vault = tempfile::tempdir().unwrap();
        let path = save_memory(vault.path(), "project", "Keep this fact.").unwrap();
        let blocked_archive = vault.path().join(MEMORY_FOLDER).join(ARCHIVE_FOLDER);
        fs::write(blocked_archive, "An existing file.").unwrap();
        let version = list_saved_memories(vault.path()).unwrap().notes[0]
            .version
            .unwrap();

        assert!(archive_saved_memory(vault.path(), "project", &version).is_err());
        assert!(
            fs::read_to_string(vault.path().join(path))
                .unwrap()
                .contains("Keep this fact.")
        );
    }

    #[test]
    fn browsing_an_empty_vault_does_not_create_a_memory_folder() {
        let vault = tempfile::tempdir().unwrap();

        assert!(list_saved_memories(vault.path()).unwrap().notes.is_empty());
        assert!(!vault.path().join(MEMORY_FOLDER).exists());
    }

    #[test]
    fn lists_saved_facts_in_order_and_skips_handwritten_lookalikes() {
        let vault = tempfile::tempdir().unwrap();
        save_memory(vault.path(), "zebra", "Last fact.").unwrap();
        save_memory(vault.path(), "alpha", "Ciel — シエル.").unwrap();

        let folder = vault.path().join(MEMORY_FOLDER);
        fs::write(folder.join("evr-personal.md"), "# Personal\n\nMy note.").unwrap();
        fs::write(
            folder.join("evr-beta.md"),
            format!("{MEMORY_MARKER}\r\n# beta\r\n\r\nEdited in Obsidian.\r\n"),
        )
        .unwrap();

        let catalog = list_saved_memories(vault.path()).unwrap();
        let names: Vec<_> = catalog
            .notes
            .iter()
            .map(|note| note.name.as_str())
            .collect();

        assert_eq!(names, ["alpha", "beta", "zebra"]);
        assert_eq!(catalog.notes[0].fact, "Ciel — シエル.");
        assert_eq!(catalog.notes[1].path, "EVR Memory/evr-beta.md");
        assert_eq!(catalog.notes[1].fact, "Edited in Obsidian.");
        assert_eq!(catalog.unreadable, 0);
    }

    #[test]
    fn saves_a_utf8_fact_at_a_stable_relative_path() {
        let vault = tempfile::tempdir().unwrap();

        let path = save_memory(vault.path(), "Project-Name", "The name is Ciel — シエル.").unwrap();

        assert_eq!(path, "EVR Memory/evr-project-name.md");
        let note = fs::read_to_string(vault.path().join(path)).unwrap();
        assert_eq!(
            note,
            "<!-- evr-memory:v1 -->\n# project-name\n\nThe name is Ciel — シエル.\n"
        );
    }

    #[test]
    fn leaves_an_existing_note_unchanged() {
        let vault = tempfile::tempdir().unwrap();
        let folder = vault.path().join(MEMORY_FOLDER);
        fs::create_dir(&folder).unwrap();
        let existing_note = folder.join("evr-project-name.md");
        fs::write(&existing_note, "My original note.").unwrap();

        assert!(save_memory(vault.path(), "project-name", "Replacement.").is_err());
        assert_eq!(
            fs::read_to_string(existing_note).unwrap(),
            "My original note."
        );
    }

    #[test]
    fn rejects_invalid_input_before_creating_the_memory_folder() {
        let vault = tempfile::tempdir().unwrap();

        assert!(save_memory(vault.path(), "../outside", "Example fact.").is_err());
        assert!(save_memory(vault.path(), "project-name", "  ").is_err());
        assert!(!vault.path().join(MEMORY_FOLDER).exists());
    }
}
