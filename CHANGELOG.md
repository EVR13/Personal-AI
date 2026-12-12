# EVR Changelog

## [Unreleased]

### Added

- Set up the Windows desktop starter with Tauri, HTML, CSS, TypeScript, and Rust.
- Displayed the packaged EVR version in the desktop app.
- Added single-message chat with a local LM Studio model and preserved drafts when sending fails.
- Streamed local chat replies as they arrive and kept partial text visible when a reply is interrupted.
- Added Stop for active replies, preserving the original draft and any visible partial text.
- Displayed LM Studio's input and output token counts for completed replies when reported.
- Added editable LM Studio port and model settings that persist across app restarts.
- Added Obsidian vault selection, restart persistence, and a disconnect action in Settings.
- Added optional read-only Obsidian excerpts with a source path on completed replies.
- Added an explicit Remember action that saves one fact as a new Markdown note in the selected vault.
- Added Correct and Forget for selected memories, with stale-edit checks and recoverable archives.
- Added optional memory suggestions from regular chats with editable review and explicit saving.
- Added automatic recall of relevant approved memories with source paths on completed replies.
- Added local Graphify relationship recall for directly linked approved memory notes.
- Added editable response preferences that can be explicitly approved from a chat suggestion.
- Added a picker for loaded LM Studio chat models in Settings.
- Added compact ICM chat directions selected locally for attachments, memories, Graphify links, and response preferences.
- Added a per-message assessment option that uses Obsidian evidence to identify gaps and recommend a next step.
- Added named folder routines with explicit approval, revocation, and approval status that persists across restarts.
- Added Run for approved folder routines, with approval and folder checks before opening File Explorer.
- Added an optional approved Obsidian checklist step that opens alongside the saved folder in one routine.
- Added a Windows tray icon that keeps EVR running when its window is closed, with Open EVR and Quit EVR actions.
- Added opt-in Windows sign-in startup in the tray and reused the running window on manual launches of the installed app.
- Added a Windows tray notification test that restores the running EVR window when its banner is selected.
- Added opt-in foreground app totals for the current EVR session, with pause controls in Settings and the tray.
- Added separately opt-in daily foreground app totals that survive restarts, with a Today view in Settings.
- Added opt-in activity questions in Chat when saved daily totals show a recurring app pattern.
- Added opt-in Windows banners for activity questions while EVR is in the tray, with click-to-review and a restart-safe cooldown.
- Added a bounded local model check that suggests lasting reply preferences from ordinary chat for explicit review.
- Added a review question when two recent corrections point to the same reply preference.
- Added bounded previous-reply context for standalone rewrites, with source labels and a stable retry target.
- Added short follow-up questions that use the latest completed reply as context.
- Added targeted follow-up questions about a specific part of the latest reply.
- Added a local Graphify export status check with graph counts and saved-memory freshness in Obsidian settings.
- Added a guided local Graphify rebuild for approved memories with export validation before replacement.
- Added an in-app Graphify rebuild suggestion after two distinct saved memories change or leave the active memory set.
- Added opt-in Windows reminders for stale Graphify exports while EVR is in the tray, with duplicate suppression across restarts.
- Added read-only diagnostics for EVR settings, LM Studio, the selected vault, and Graphify, with explanations and suggested next steps for review.
- Added read-only diagnostics for EVR settings, LM Studio, the selected vault, and Graphify, with explanations and suggested next steps for review.
- Added per-vault automatic chat learning using LM Studio, with a local record of saved, skipped, and failed decisions.
- Opened up the graph canvas, separated the Ask EVR dock, and moved learning decisions into a dedicated History view.

### Changed

- Opened EVR to a dark graph workspace with approved memories, verified Graphify links, saved routines, and record-aware Chat drafts.
- Replaced the starter screen with a scrollable chat exchange, a persistent composer, and a dedicated LM Studio settings dialog.
- Centered the EVR window at startup.
- Changed the chat composer to send on Enter and add a line on Shift+Enter.
- Redesigned the Chat-first workspace and added a Memory view with saved note previews and a Use in chat action.
- Matched Chat and Memory to the graph workspace and organized Settings into categories with direct review shortcuts.
