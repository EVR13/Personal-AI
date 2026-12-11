use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use tauri::{AppHandle, Manager};
use tempfile::{Builder, NamedTempFile, TempDir};

use super::{
    SavedMemory, list_saved_memories, open_child_folder, open_graphify_export,
    required_memory_folder, resolve_note_file, stage_note, validate_fact, with_selected_vault,
};
use crate::connection_settings::{open_database, read_settings};
use crate::graphify::read_rebuilt_export;

#[derive(Default)]
pub(crate) struct RebuildState(Mutex<Option<Rebuild>>);

#[cfg(windows)]
pub(super) fn has_prepared_rebuild(app: &AppHandle, vault: &Path) -> Result<bool, String> {
    let state = app.state::<RebuildState>();
    let current = state
        .0
        .lock()
        .map_err(|_| "Could not access the rebuild.")?;
    Ok(current
        .as_ref()
        .is_some_and(|rebuild| rebuild.vault == vault))
}

struct Rebuild {
    vault: PathBuf,
    folder: TempDir,
    captured_at: SystemTime,
    versions: Vec<(String, [u8; 32])>,
}

#[derive(serde::Serialize)]
pub(crate) struct RebuildInstructions {
    folder: String,
    notes: usize,
    port: u16,
    model: String,
}

fn eligible_notes(vault: &Path) -> Result<Vec<SavedMemory>, String> {
    let catalog = list_saved_memories(vault)?;
    if catalog.unreadable > 0 {
        return Err("Some saved memories could not be read. Check the vault and try again.".into());
    }

    Ok(catalog
        .notes
        .into_iter()
        .filter(|note| note.version.is_some() && validate_fact(&note.fact).is_ok())
        .collect())
}

fn note_versions(notes: &[SavedMemory]) -> Vec<(String, [u8; 32])> {
    notes
        .iter()
        .filter_map(|note| note.version.map(|version| (note.name.clone(), version)))
        .collect()
}

fn prepare_rebuild(vault: &Path) -> Result<Rebuild, String> {
    let captured_at = SystemTime::now();
    let notes = eligible_notes(vault)?;
    if notes.is_empty() {
        return Err("Save at least one memory in this vault before preparing a rebuild.".into());
    }

    let folder = Builder::new()
        .prefix("evr-graphify-")
        .tempdir()
        .map_err(|error| format!("Could not create a temporary rebuild folder. {error}"))?;

    for note in &notes {
        let filename = format!("evr-{}.md", note.name);
        let fact = validate_fact(&note.fact)?;
        stage_note(folder.path(), &note.name, fact)?
            .persist_noclobber(folder.path().join(filename))
            .map_err(|error| format!("Could not prepare a saved memory. {}", error.error))?;
    }

    Ok(Rebuild {
        vault: vault.to_path_buf(),
        folder,
        captured_at,
        versions: note_versions(&notes),
    })
}

fn apply_rebuild(vault: &Path, rebuild: &Rebuild) -> Result<(), String> {
    if vault != rebuild.vault.as_path() {
        return Err("The selected vault changed. Prepare a rebuild for this vault.".into());
    }

    let stage = fs::canonicalize(rebuild.folder.path())
        .map_err(|_| "The temporary folder is unavailable. Prepare a new rebuild.")?;
    let staged_output = open_child_folder(&stage, "graphify-out", false)?
        .ok_or("Run Graphify in the prepared folder first.")?;
    let candidate = resolve_note_file(&staged_output, &staged_output.join("graph.json"))?
        .ok_or("The rebuilt graph.json must be a regular file in graphify-out.")?;
    let file = fs::File::open(candidate).map_err(|_| "Could not open the rebuilt graph.json.")?;
    let filenames = rebuild
        .versions
        .iter()
        .map(|(name, _)| format!("evr-{name}.md"));
    let bytes = read_rebuilt_export(file, filenames)?;

    // Reuse the export path checks before replacing an existing file.
    drop(open_graphify_export(vault)?);
    let memory = required_memory_folder(vault, false)?;
    let output = open_child_folder(&memory, "graphify-out", true)?
        .ok_or("Could not open the vault’s graphify-out folder.")?;
    let mut pending = NamedTempFile::new_in(&output)
        .map_err(|error| format!("Could not prepare the replacement export. {error}"))?;

    // Keep edits made after the snapshot visible to the existing freshness check.
    pending
        .write_all(&bytes)
        .and_then(|_| pending.as_file().set_modified(rebuild.captured_at))
        .and_then(|_| pending.as_file().sync_all())
        .map_err(|error| format!("Could not write the replacement export. {error}"))?;

    if note_versions(&eligible_notes(vault)?) != rebuild.versions {
        return Err(
            "Saved memories changed. Prepare a fresh rebuild and run Graphify again.".into(),
        );
    }

    pending
        .persist(output.join("graph.json"))
        .map_err(|error| format!("Could not replace the current export. {}", error.error))?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn prepare_graphify_rebuild(
    app: AppHandle,
) -> Result<RebuildInstructions, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RebuildState>();
        let mut current = state
            .0
            .lock()
            .map_err(|_| "Could not access the rebuild.")?;
        let settings = read_settings(&open_database(&app)?)?;
        let rebuild = with_selected_vault(&app, prepare_rebuild)?;
        let instructions = RebuildInstructions {
            folder: rebuild.folder.path().to_string_lossy().into_owned(),
            notes: rebuild.versions.len(),
            port: settings.port,
            model: settings.model,
        };
        *current = Some(rebuild);
        Ok(instructions)
    })
    .await
    .map_err(|_| "Could not finish preparing the rebuild.".to_owned())?
}

#[tauri::command]
pub(crate) async fn apply_graphify_rebuild(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RebuildState>();
        let mut current = state
            .0
            .lock()
            .map_err(|_| "Could not access the rebuild.")?;
        let rebuild = current.as_ref().ok_or("Prepare a rebuild first.")?;
        with_selected_vault(&app, |vault| apply_rebuild(vault, rebuild))?;
        *current = None;
        Ok(())
    })
    .await
    .map_err(|_| "Could not finish applying the rebuild.".to_owned())?
}

#[tauri::command]
pub(crate) async fn discard_graphify_rebuild(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RebuildState>();
        *state
            .0
            .lock()
            .map_err(|_| "Could not access the rebuild.")? = None;
        Ok(())
    })
    .await
    .map_err(|_| "Could not finish discarding the rebuild.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::save_memory;

    const COMPLETE: &[u8] =
        br#"{"nodes":[{"id":"pilot","source_file":"evr-pilot.md"}],"links":[]}"#;

    #[test]
    fn rebuild_replaces_the_export_only_after_source_validation() {
        let vault = tempfile::tempdir().unwrap();
        save_memory(vault.path(), "pilot", "The pilot uses a Cedar Beacon.").unwrap();
        let live = vault.path().join("EVR Memory").join("graphify-out");
        fs::create_dir(&live).unwrap();
        fs::write(live.join("graph.json"), b"old export").unwrap();

        let rebuild = prepare_rebuild(vault.path()).unwrap();
        let staged = rebuild.folder.path().join("graphify-out");
        fs::create_dir(&staged).unwrap();
        let candidate = staged.join("graph.json");

        fs::write(&candidate, br#"{"nodes":[],"links":[]}"#).unwrap();
        assert!(apply_rebuild(vault.path(), &rebuild).is_err());
        assert_eq!(fs::read(live.join("graph.json")).unwrap(), b"old export");

        fs::write(candidate, COMPLETE).unwrap();
        apply_rebuild(vault.path(), &rebuild).unwrap();
        assert_eq!(fs::read(live.join("graph.json")).unwrap(), COMPLETE);
    }

    #[test]
    fn rebuild_rejects_notes_added_after_preparation() {
        let vault = tempfile::tempdir().unwrap();
        save_memory(vault.path(), "pilot", "The pilot uses a Cedar Beacon.").unwrap();
        let rebuild = prepare_rebuild(vault.path()).unwrap();

        let staged = rebuild.folder.path().join("graphify-out");
        fs::create_dir(&staged).unwrap();
        fs::write(staged.join("graph.json"), COMPLETE).unwrap();
        save_memory(vault.path(), "checklist", "The checklist is ready.").unwrap();

        let error = apply_rebuild(vault.path(), &rebuild).unwrap_err();
        assert!(error.contains("Saved memories changed"));
        assert!(
            !vault
                .path()
                .join("EVR Memory/graphify-out/graph.json")
                .exists()
        );
    }
}
