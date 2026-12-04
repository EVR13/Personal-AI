# EVR

EVR is a Windows desktop assistant built with Tauri, HTML, CSS, TypeScript, and Rust. Its application identifier is `com.evr13.evr`.

## Development

From this repository's root, run these commands in PowerShell.

```powershell
npm.cmd ci
npm.cmd run tauri dev
```

## Local chat

Start LM Studio’s local server and load your model. Open **LM Studio settings** in EVR to change the port or model ID. The defaults are port `5985` and model `prism-ml/bonsai-27b`.

EVR saves the port and model ID in `%LOCALAPPDATA%\com.evr13.evr\evr-settings.sqlite3`. If LM Studio requires an API token, set `EVR_LM_STUDIO_TOKEN` in the environment before starting EVR. The database stores the port and model ID only.

## Project layout

- `index.html` and `src/` contain the interface.
- `src/chat.ts` displays the latest exchange in memory and handles streaming and Stop. `src/connection-settings.ts` controls the settings dialog and the saved model and port shown in the header.
- `src-tauri/` contains Rust commands, Tauri permissions, and Windows packaging configuration.
- `package.json` supplies the packaged app version. The desktop app reads that version at runtime.
- `CHANGELOG.md` tracks changes under Unreleased until a release is verified.

Keep both lockfiles in Git. Store personal vaults, live app data, and credentials outside the repository.
