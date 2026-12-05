use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use tauri::AppHandle;
use tempfile::NamedTempFile;

use crate::obsidian_vault::load_obsidian_vault;
use crate::vault_note::read_note_text;

const MEMORY_FOLDER: &str = "EVR Memory";
const MEMORY_MARKER: &str = "<!-- evr-memory:v1 -->";
const MAX_NAME_LENGTH: usize = 48;
const MAX_FACT_LENGTH: usize = 600;

#[tauri::command]
pub async fn remember_fact(app: AppHandle, name: String, fact: String) -> Result<String, String> {
    let vault = load_obsidian_vault(app)
        .await?
        .ok_or_else(|| "Choose an Obsidian vault in Settings first.".to_owned())?;

    tauri::async_runtime::spawn_blocking(move || save_memory(Path::new(&vault), &name, &fact))
        .await
        .map_err(|_| "Could not finish saving the memory.".to_owned())?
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

fn save_memory(vault: &Path, name: &str, fact: &str) -> Result<String, String> {
    let name = normalize_memory_name(name)?;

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

    let folder = open_memory_folder(vault, true)?
        .ok_or_else(|| "The EVR Memory folder is unavailable.".to_owned())?;
    let filename = format!("evr-{name}.md");
    let destination = folder.join(&filename);

    let mut draft = NamedTempFile::new_in(&folder)
        .map_err(|error| format!("Could not prepare a memory note. {error}"))?;
    writeln!(draft, "{MEMORY_MARKER}\n# {name}\n\n{fact}")
        .map_err(|error| format!("Could not write the memory note. {error}"))?;
    draft
        .as_file()
        .sync_all()
        .map_err(|error| format!("Could not finish writing the memory note. {error}"))?;

    draft.persist_noclobber(&destination).map_err(|error| {
        if error.error.kind() == ErrorKind::AlreadyExists {
            "A note with that name already exists. Choose a different name.".to_owned()
        } else {
            format!("Could not save the memory note. {}", error.error)
        }
    })?;

    Ok(format!("{MEMORY_FOLDER}/{filename}"))
}

fn open_memory_folder(vault: &Path, create: bool) -> Result<Option<PathBuf>, String> {
    let root = fs::canonicalize(vault)
        .map_err(|_| "The selected vault is unavailable. Check Settings.".to_owned())?;
    if !root.is_dir() {
        return Err("The selected vault is unavailable. Check Settings.".to_owned());
    }

    let folder = root.join(MEMORY_FOLDER);
    if create {
        match fs::create_dir(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Could not create the EVR Memory folder. {error}")),
        }
    }

    let metadata = match fs::symlink_metadata(&folder) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound && !create => return Ok(None),
        Err(error) => return Err(format!("Could not inspect the EVR Memory folder. {error}")),
    };
    if !metadata.is_dir() || is_redirected(&metadata) {
        return Err("EVR Memory must be a regular folder inside the vault.".to_owned());
    }

    let resolved = fs::canonicalize(&folder)
        .map_err(|error| format!("Could not locate the EVR Memory folder. {error}"))?;
    if resolved.parent() != Some(root.as_path()) {
        return Err("EVR Memory must be directly inside the selected vault.".to_owned());
    }

    Ok(Some(resolved))
}

#[derive(serde::Serialize)]
struct SavedMemory {
    name: String,
    path: String,
    fact: String,
    truncated: bool,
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

fn list_saved_memories(vault: &Path) -> Result<MemoryCatalog, String> {
    let mut catalog = MemoryCatalog::default();
    let Some(folder) = open_memory_folder(vault, false)? else {
        return Ok(catalog);
    };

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

        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            catalog.unreadable += 1;
            continue;
        };
        if !metadata.is_file() || is_redirected(&metadata) {
            continue;
        }

        let Ok(resolved) = fs::canonicalize(&path) else {
            catalog.unreadable += 1;
            continue;
        };
        if resolved.parent() != Some(folder.as_path()) {
            continue;
        }

        let Ok(file) = fs::File::open(resolved) else {
            catalog.unreadable += 1;
            continue;
        };
        let Ok((text, truncated)) = read_note_text(file) else {
            catalog.unreadable += 1;
            continue;
        };

        let expected_title = format!("# {name}");
        let mut lines = text.lines();
        if lines.next() != Some(MEMORY_MARKER)
            || lines.next() != Some(expected_title.as_str())
            || lines.next() != Some("")
        {
            continue;
        }

        catalog.notes.push(SavedMemory {
            name: name.to_owned(),
            path: format!("{MEMORY_FOLDER}/{filename}"),
            fact: lines.collect::<Vec<_>>().join("\n"),
            truncated,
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
