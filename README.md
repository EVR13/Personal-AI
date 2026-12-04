# EVR

EVR is a Windows desktop assistant built with Tauri, HTML, CSS, TypeScript, and Rust. Its application identifier is `com.evr13.evr`.

## Development

From this repository's root, run these commands in PowerShell.

```powershell
npm.cmd ci
npm.cmd run tauri dev
```

## Project layout

- `index.html` and `src/` contain the interface.
- `src-tauri/` contains Rust commands, Tauri permissions, and Windows packaging configuration.
- `package.json` supplies the packaged app version. The desktop app reads that version at runtime.
- `CHANGELOG.md` tracks changes under Unreleased until a release is verified.

Keep both lockfiles in Git. Store personal vaults, live app data, and credentials outside the repository.
