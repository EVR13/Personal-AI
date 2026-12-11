use std::path::Path;
use std::time::UNIX_EPOCH;

use tauri::AppHandle;

use super::{
    graphify_note_modified, list_saved_memories, load_obsidian_vault, open_graphify_export,
    open_memory_folder, validate_fact,
};
use crate::graphify::approved_note_pairs;

#[derive(serde::Serialize)]
struct GraphNote {
    name: String,
    path: String,
    fact: String,
    modified_ms: Option<u64>,
}

#[derive(serde::Serialize)]
pub(crate) struct WorkspaceGraph {
    notes: Vec<GraphNote>,
    pairs: Vec<[String; 2]>,
    export: &'static str,
    unreadable_notes: usize,
}

fn read_workspace(vault: &Path) -> Result<WorkspaceGraph, String> {
    let catalog = list_saved_memories(vault)?;
    let folder = open_memory_folder(vault, false)?;

    let dated_notes: Vec<_> = catalog
        .notes
        .into_iter()
        .filter(|note| !note.truncated && validate_fact(&note.fact).is_ok())
        .map(|note| {
            let modified = folder
                .as_deref()
                .and_then(|folder| graphify_note_modified(folder, &note.path));
            (note, modified)
        })
        .collect();

    let (pairs, export) = match open_graphify_export(vault) {
        Ok(Some((folder, file))) => {
            let graph_time = file.metadata().and_then(|meta| meta.modified()).ok();
            let eligible: Vec<_> = dated_notes
                .iter()
                .filter(|(_, modified)| {
                    matches!((*modified, graph_time), (Some(note), Some(graph)) if note <= graph)
                })
                .map(|(note, _)| note.path.as_str())
                .collect();

            match approved_note_pairs(file, &folder, &eligible) {
                Ok(pairs) => (pairs, "readable"),
                Err(_) => (Vec::new(), "unavailable"),
            }
        }
        Ok(None) => (Vec::new(), "missing"),
        Err(_) => (Vec::new(), "unavailable"),
    };

    let notes = dated_notes
        .into_iter()
        .map(|(note, modified)| GraphNote {
            name: note.name,
            path: note.path,
            fact: note.fact,
            modified_ms: modified
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .and_then(|duration| u64::try_from(duration.as_millis()).ok()),
        })
        .collect();

    Ok(WorkspaceGraph {
        notes,
        pairs,
        export,
        unreadable_notes: catalog.unreadable,
    })
}

#[tauri::command]
pub(crate) async fn load_workspace_graph(app: AppHandle) -> Result<Option<WorkspaceGraph>, String> {
    let Some(vault) = load_obsidian_vault(app.clone()).await? else {
        return Ok(None);
    };

    let checked = vault.clone();
    let graph = tauri::async_runtime::spawn_blocking(move || read_workspace(Path::new(&checked)))
        .await
        .map_err(|_| "Could not finish reading the graph workspace.".to_owned())??;

    if load_obsidian_vault(app).await?.as_deref() != Some(vault.as_str()) {
        return Err("The selected vault changed. Refresh the workspace.".to_owned());
    }

    Ok(Some(graph))
}
