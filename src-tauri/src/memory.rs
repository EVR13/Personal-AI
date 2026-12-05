use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use tauri::AppHandle;
use tempfile::NamedTempFile;

use crate::obsidian_vault::load_obsidian_vault;

const MEMORY_FOLDER: &str = "EVR Memory";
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

fn save_memory(vault: &Path, name: &str, fact: &str) -> Result<String, String> {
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

    let folder = open_memory_folder(vault)?;
    let filename = format!("evr-{name}.md");
    let destination = folder.join(&filename);

    let mut draft = NamedTempFile::new_in(&folder)
        .map_err(|error| format!("Could not prepare a memory note. {error}"))?;
    writeln!(draft, "<!-- evr-memory:v1 -->\n# {name}\n\n{fact}")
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

fn open_memory_folder(vault: &Path) -> Result<PathBuf, String> {
    let root = fs::canonicalize(vault)
        .map_err(|_| "The selected vault is unavailable. Check Settings.".to_owned())?;
    if !root.is_dir() {
        return Err("The selected vault is unavailable. Check Settings.".to_owned());
    }

    let folder = root.join(MEMORY_FOLDER);
    match fs::create_dir(&folder) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(format!("Could not create the EVR Memory folder. {error}")),
    }

    let metadata = fs::symlink_metadata(&folder)
        .map_err(|error| format!("Could not inspect the EVR Memory folder. {error}"))?;
    if !metadata.is_dir() || is_redirected(&metadata) {
        return Err("EVR Memory must be a regular folder inside the vault.".to_owned());
    }

    let resolved = fs::canonicalize(&folder)
        .map_err(|error| format!("Could not locate the EVR Memory folder. {error}"))?;
    if resolved.parent() != Some(root.as_path()) {
        return Err("EVR Memory must be directly inside the selected vault.".to_owned());
    }

    Ok(resolved)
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
