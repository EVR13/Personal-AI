use std::fs::{File, canonicalize};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use tauri::AppHandle;

use crate::obsidian_vault::load_obsidian_vault;

pub(crate) const MAX_NOTE_BYTES: usize = 4 * 1024;
const MAX_NOTE_PATH_LENGTH: usize = 500;

#[derive(serde::Serialize)]
pub(crate) struct VaultSource {
    pub(crate) path: String,
    pub(crate) truncated: bool,
}

pub(crate) struct NoteExcerpt {
    pub(crate) source: VaultSource,
    pub(crate) text: String,
}

pub(crate) async fn load_note_excerpt(
    app: AppHandle,
    note_path: String,
) -> Result<NoteExcerpt, String> {
    let vault_path = load_obsidian_vault(app)
        .await?
        .ok_or_else(|| "Choose an Obsidian vault in Settings first.".to_owned())?;

    tauri::async_runtime::spawn_blocking(move || read_note(Path::new(&vault_path), &note_path))
        .await
        .map_err(|_| "Could not finish reading the Obsidian note.".to_owned())?
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn is_regular_component(component: Component<'_>) -> bool {
    let Component::Normal(name) = component else {
        return false;
    };

    let name = name.to_string_lossy();
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device_number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));

    !name.ends_with([' ', '.'])
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !matches!(
            device_number,
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
}

fn validate_relative_path(input: &str) -> Result<&Path, String> {
    let input = input.trim();
    let relative = Path::new(input);

    if input.is_empty()
        || input.encode_utf16().count() > MAX_NOTE_PATH_LENGTH
        || input.chars().any(|character| {
            character.is_control() || matches!(character, ':' | '<' | '>' | '"' | '|' | '?' | '*')
        })
        || !relative.components().all(is_regular_component)
        || !is_markdown(relative)
    {
        return Err(
            "Enter a Markdown path inside the selected vault, such as Projects/EVR.md.".to_owned(),
        );
    }

    Ok(relative)
}

pub(crate) fn resolve_note_path(vault: &Path, input: &str) -> Result<(PathBuf, String), String> {
    let relative = validate_relative_path(input)?;
    let root = canonicalize(vault)
        .map_err(|_| "The selected vault is unavailable. Check Settings.".to_owned())?;
    if !root.is_dir() {
        return Err("The selected vault is unavailable. Check Settings.".to_owned());
    }

    let mut candidate = root.clone();
    for part in relative.iter() {
        candidate.push(part);
    }

    let resolved = canonicalize(candidate)
        .map_err(|_| "Could not find the note. Check its path inside the vault.".to_owned())?;
    let source = resolved
        .strip_prefix(&root)
        .map_err(|_| "The selected note resolves outside the vault.".to_owned())?;
    if !is_markdown(source) || !resolved.is_file() {
        return Err("Choose a Markdown file inside the selected vault.".to_owned());
    }

    let source_path = source.to_string_lossy().replace('\\', "/");
    Ok((resolved, source_path))
}

fn read_note(vault: &Path, input: &str) -> Result<NoteExcerpt, String> {
    let (resolved, source_path) = resolve_note_path(vault, input)?;
    let file = File::open(&resolved).map_err(|_| "Could not open the Obsidian note.".to_owned())?;
    let (text, truncated) = read_note_text(file)?;

    Ok(NoteExcerpt {
        source: VaultSource {
            path: source_path,
            truncated,
        },
        text,
    })
}

pub(crate) fn read_note_text(reader: impl Read) -> Result<(String, bool), String> {
    let mut bytes = Vec::new();
    reader
        .take((MAX_NOTE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the Obsidian note.".to_owned())?;

    let truncated = bytes.len() > MAX_NOTE_BYTES;
    bytes.truncate(MAX_NOTE_BYTES);

    let invalid_encoding = || "Save the Obsidian note as UTF-8.".to_owned();
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) if truncated && error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).map_err(|_| invalid_encoding())?
        }
        Err(_) => return Err(invalid_encoding()),
    };

    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err("The note has no text in the portion EVR can read.".to_owned());
    }

    Ok((text.to_owned(), truncated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_relative_markdown_and_rejects_unsafe_paths() {
        assert!(validate_relative_path("Projects/My Note.MD").is_ok());

        for input in [
            "../Outside.md",
            "/Outside.md",
            "C:Outside.md",
            "Note.md:private.md",
            "CON.md",
            "Projects/Notes.txt",
        ] {
            assert!(validate_relative_path(input).is_err(), "{input}");
        }
    }

    #[test]
    fn truncates_without_splitting_a_utf8_character() {
        let prefix = "a".repeat(MAX_NOTE_BYTES - 1);
        let input = format!("{prefix}é trailing text");

        let (text, truncated) = read_note_text(input.as_bytes()).unwrap();

        assert!(truncated);
        assert_eq!(text, prefix);
    }

    #[test]
    fn rejects_invalid_utf8_and_empty_notes() {
        assert!(read_note_text(&b"note \xff"[..]).is_err());
        assert!(read_note_text(" \n".as_bytes()).is_err());
    }
}
