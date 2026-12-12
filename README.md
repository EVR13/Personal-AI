# EVR

EVR is a Windows desktop assistant built with Tauri, HTML, CSS, TypeScript, and Rust. Its application identifier is `com.evr13.evr`.

## Development

From this repository's root, run these commands in PowerShell.

```powershell
npm.cmd ci
npm.cmd run tauri dev
```

## Settings navigation

Open **Settings** from the top bar and choose a category.

| Category        | Controls                                                                                 |
| --------------- | ---------------------------------------------------------------------------------------- |
| **Model**       | LM Studio connection, loaded models, and response preferences                            |
| **Memory**      | Obsidian vault, automatic learning, Learning history shortcut, and Graphify              |
| **Windows**     | Sign-in startup, foreground app tracking, activity questions, and activity notifications |
| **Routines**    | Saved folders, checklist approval, and Run                                               |
| **Diagnostics** | Read-only checks and improvement proposals                                               |

Settings returns to the last category you used during the current launch. Review actions open the relevant category directly. In **Menu → Memory**, expand **Remember a fact** to save a note manually.

## Windows tray

Closing the EVR window with **X** or **Alt+F4** keeps EVR running in the Windows system tray. Left-click the EVR icon or right-click it and choose **Open EVR** to restore the same window. If the icon is tucked away, check **Show hidden icons**.

Choose **Quit EVR** from the tray menu to end the session. Save anything you want to keep before quitting. Drafts and the current chat exchange live in the running session.

In an installed Windows build, open **Settings → Windows → Windows startup** and select **Start EVR when I sign in to Windows**. This registers EVR for the current Windows account. EVR starts in the tray after sign-in. Opening the installed app again restores the running window.

Windows **Settings → Apps → Startup** controls whether registered apps may launch. Turn startup off in EVR before uninstalling a test build. If the app moves to another location, turn startup off and back on from the new installation.

## Windows notifications

In an installed Windows build, right-click the EVR tray icon and choose **Send test notification**. Select the banner while it is visible to restore the running EVR window. If the banner has expired, use **Open EVR** from the tray.

If the banner is missing, check **Windows Settings → System → Notifications** for EVR's banner setting and **Do Not Disturb**.

In the installed app, enable **Suggest questions from saved app activity** and **Show Windows notifications for activity questions** under **Settings → Windows → Foreground activity**. When EVR is closed to the tray, it checks saved totals on hide and periodically while running. A qualifying pattern can request one generic banner per seven days. App names and usage evidence are shown in Chat.

Select the banner while it is visible to restore EVR and review the question. If a dialog is open, close it normally to continue to the question. If the banner expires, use **Open EVR** from the tray and open Chat. **Dismiss for a week** also defers activity banners. Turning either setting off stops new requests after EVR applies the change. Windows may still display a banner already queued.

EVR remembers the notification choice in local WebView storage. The request cooldown is stored in `%LOCALAPPDATA%\com.evr13.evr\evr-activity-toast-after.txt`.

In the installed Windows app, enable **Show Windows reminders for Graphify rebuilds** under **Settings → Obsidian vault → Graphify export**. This setting starts off. EVR checks the selected vault when it hides to the tray and about every five minutes while hidden. A readable export that meets the in-app rebuild threshold can request one generic banner per newer export for that vault. EVR waits while a rebuild is prepared. Selecting the banner restores EVR. Use **Review rebuild** in the app or open the rebuild controls from Settings.

EVR stores the Graphify reminder choice, hashed vault identifiers, and the latest notified export timestamps in `%LOCALAPPDATA%\com.evr13.evr\evr-graphify-notifications.json`. The tray worker schedules the check, and `src-tauri/src/memory/graphify_notifications.rs` owns the setting and reminder record. Quit EVR before copying or restoring that file. Turning reminders off stops new requests. Windows can still display a banner it already received.

## Foreground app totals

Open **Settings → Foreground activity** and choose **Start tracking** to measure approximate foreground time by executable name. EVR keeps tracking while its window is in the tray. Use **Refresh totals** to update the display.

Select **Save daily totals on this device** before starting or resuming to save newly measured time by Windows local date. Use **View totals → This session** for time since this EVR launch and **View totals → Today** for saved time across launches. The saving option starts unchecked at each launch.

Choose **Pause tracking** in Settings or **Pause app tracking** from the tray to pause measurement. **Quit EVR** clears the session totals. Saved daily totals survive Quit. Each launch starts with tracking off, including a launch at Windows sign-in.

EVR stores dates, executable names, and accumulated durations in `%LOCALAPPDATA%\com.evr13.evr\evr-app-activity.sqlite3`. This local SQLite file is unencrypted and separate from the settings database. To back up the activity history, quit EVR from the tray before copying the file.

Totals estimate how long an app stays in the foreground between samples. Brief visits can be missed, and time can count while a selected app is idle. An interval that crosses midnight counts toward the session total only.

Enable **Suggest questions from saved app activity** to let EVR check the last seven Windows local dates while the window is focused. EVR asks one question in Chat when an app has at least 20 minutes of saved foreground time on three or more of those dates. It checks on launch, on focus, and every five minutes while focused.

**Draft a question** prepares an editable chat message when the composer is empty and has no attachment or assessment selected. The local model is called when you send the draft. **Dismiss for a week** hides activity questions for seven days. EVR remembers this choice and the opt-in in local WebView storage.

## Local chat

EVR can suggest a lasting response preference from ordinary chat, such as “Long replies are hard for me to follow.” In the suggestion card, choose **Review → Apply to future replies…**. Review the draft in Settings and choose **Save preferences** to activate it. You can also edit the wording directly in **Settings → Model → Response preferences**. Saving an empty field returns EVR to the model’s defaults. A different style requested in the current message takes priority.

EVR can also ask **Remember this preference?** after two matching corrections within the last eight completed ordinary chat turns. Start with a regular question, then try “That reply was too long” and “Your answer was too wordy” on separate turns.

After a completed reply, send a standalone rewrite such as “Make that shorter” or a short follow-up such as “Why?” or “Can you give an example?” EVR sends up to 4 KiB of the latest reply's visible text in one local model request. The source label identifies when a previous reply or its excerpt was used. A successful answer becomes the next target. Stop and connection errors leave the draft and its original target available for retry. Starting another topic clears the old target. The reply copy lives in memory for the current EVR launch.

You can also ask about a particular part of the latest reply. Try “Why did you recommend the second option?”, “What do you mean by step 2?”, or “In your last reply, what does quorum mean?” A question with its own topic, such as “Can you explain the second step in setting up Rust?”, follows the normal chat route.

The correction check recognizes common English feedback about brevity, detail, plain language, bullets, and paragraphs. It uses zero additional model requests and keeps only correction categories and recent turn positions for the current launch. Opposing feedback clears that category's recent evidence. EVR asks once per category per launch and skips wording that already matches an approved preference. Choose **Review → Apply to future replies… → Save preferences** to approve the wording.

Press **Enter** in the message box to send, or **Shift+Enter** to add a new line.

Start LM Studio’s local server and load your model. In EVR, open **Settings → Model → LM Studio**, check the port, and choose **Detect loaded models**. Pick a model and click **Save settings** to use it. You can also enter a Model ID manually. The defaults are port `5985` and model `prism-ml/bonsai-27b`.

EVR saves its connection settings in `%LOCALAPPDATA%\com.evr13.evr\evr-settings.sqlite3`. If LM Studio requires an API token, set `EVR_LM_STUDIO_TOKEN` in the environment before starting EVR.

EVR uses short ICM-style directions from `src-tauri/context` when an attachment, recalled memory, Graphify link, or approved response preference applies. Rust selects the directions and sends one LM Studio request. Plain chat without preferences or evidence sends the original message. Compare input tokens using the same model, prompt, notes, and preferences to measure the effect of changes to these directions.

In Chat, select **Assess with notes** to ask EVR what the evidence supports, what is missing, and what to do next. EVR uses the attached note when present, or recalls relevant approved memories. If EVR finds no relevant notes, attach one and retry. A successful assessment clears the checkbox. Stop and errors preserve it with the draft.

## Obsidian vault

Open **Settings** and use **Choose vault folder** under **Obsidian vault**. Select the root folder of your vault. EVR stores the selected path in its local settings database. **Disconnect vault** clears the saved path and leaves your vault files in place. To reference a note, enter its vault-relative Markdown path in the composer. EVR includes up to 4 KiB of text from the beginning of that note and shows its path on the completed reply.

The workspace graph opens first. Browse linked memories, other saved memories, and routines. Drag the graph to pan, use the zoom and Fit controls, or search by record title. Select a record to inspect it. On narrow windows, record details open in a bottom sheet. The chart counts the latest edit dates of the current approved notes across seven days.

**Draft in Chat** creates an editable question with the selected memory attached or the selected routine named in the draft. Use **Ask EVR** to open Chat directly. Open **Menu → Memory** to browse, correct, forget, or remember facts. **Use in chat** attaches the selected note to your draft. **Refresh** reads changes made in Obsidian.

For ordinary chat, EVR can automatically include up to two relevant facts from the selected vault’s `EVR Memory` folder. It matches keywords locally, caps the serialized memory context at 1,200 bytes, and shows the included note paths on the completed reply. An explicitly attached note takes precedence. Corrected facts are read from disk on the next send, and forgotten notes are outside the active memory list.

EVR can read a local Graphify export at `EVR Memory/graphify-out/graph.json` in the selected vault. When keyword recall finds one fact, a direct Graphify link can supply a second approved fact within the existing context budget. Build the graph from the notes you want connected, use the local LM Studio endpoint for Markdown extraction, and rebuild after editing linked notes.

In **Settings → Memory → Obsidian vault → Graphify export**, choose **Refresh Graphify status** to check whether EVR can read the export. EVR shows its node and link counts, modification time, and how many saved memories are newer. Rebuild the export and refresh after adding or editing memories you want included. The timestamp check helps spot changes since export. Individual chats still need a relevant approved link before EVR uses the graph.

EVR suggests a rebuild when it finds at least two distinct changes against the selected vault’s readable export. It counts newer approved notes and managed note sources in the export that no longer match an active saved memory. EVR checks after saving, correcting, or forgetting a memory, when the app regains focus, and when you refresh Memory. **Review rebuild** opens the existing Settings controls. **Dismiss** hides the suggestion for that export during the current EVR session. If the vault has no eligible memories left, Settings shows the missing sources without prompting you to rebuild.

### Rebuild the local memory graph

Install the Graphify version used for this workflow once in a dedicated Python environment.

```powershell
$evrGraphEnv = Join-Path $env:LOCALAPPDATA 'EVR-Graphify'
py -3 -m venv $evrGraphEnv
$evrGraphPython = Join-Path $evrGraphEnv 'Scripts\python.exe'
& $evrGraphPython -m pip install 'graphifyy[openai]==0.9.126'
```

Start LM Studio, load the saved model, and choose **Settings → Obsidian vault → Graphify export → Rebuild Graphify export → Prepare rebuild**. EVR copies eligible approved memories into a temporary folder. Use the prepared folder, port, and model displayed in Settings. Run this block in a separate PowerShell tab so the local endpoint settings stay in that tab.

```powershell
$evrGraphPython = Join-Path $env:LOCALAPPDATA 'EVR-Graphify\Scripts\python.exe'
if (-not (Test-Path -LiteralPath $evrGraphPython -PathType Leaf)) {
    throw 'Install Graphify in the EVR-Graphify environment first.'
}

$evrStage = Read-Host 'Paste the prepared folder shown in EVR'
$evrPort = [uint16](Read-Host 'Enter the LM Studio port shown in EVR')
$evrModel = Read-Host 'Paste the model ID shown in EVR'
$env:OPENAI_BASE_URL = "http://127.0.0.1:$evrPort/v1"
$env:OPENAI_API_KEY = if ($env:EVR_LM_STUDIO_TOKEN) { $env:EVR_LM_STUDIO_TOKEN } else { 'local' }
$env:NO_PROXY = '127.0.0.1,localhost'

Push-Location -LiteralPath $evrStage -ErrorAction Stop
try {
    & $evrGraphPython -m graphify extract . --backend openai --model $evrModel --max-concurrency 1 --no-cluster
    if ($LASTEXITCODE -ne 0) {
        throw 'Graphify failed. Check its output before trying again.'
    }
    Get-Item -LiteralPath '.\graphify-out\graph.json' -ErrorAction Stop
} finally {
    Pop-Location
}
```

After Graphify succeeds, choose **Apply rebuilt export**. EVR checks the file format, the 1 MiB size limit, source coverage, and whether the saved memories changed since preparation. It replaces the previous export only after those checks succeed. A missing source can mean the local model skipped a note. Review the Graphify output or retry with another loaded local model. Use **Discard rebuild** to remove the temporary copy after Graphify has stopped.

After a regular chat, EVR may suggest one preference, tool choice, or routine. With a vault selected, open **Review** to edit the name and wording, then choose **Save memory** to create the note. **Dismiss** clears the suggestion for the current session.

Direct phrase matches use zero extra model requests. For an unmatched short message that looks like a lasting reply preference, EVR can check it after the reply with one extra local LM Studio request. The check has a 12-second timeout and a 96-token output cap. It uses only the current user message as evidence. Notes assessments, explicit attachments, temporary requests, and messages with an opt-out such as “Do not save this” skip the extra check. Sending another message cancels EVR’s pending check. The chat status displays separate counts when LM Studio reports token usage for the check.

Select a fact in **Memory** to **Correct** or **Forget** it. Correct keeps the note’s path. Forget moves the note into a unique folder under `EVR Memory/Archive` and changes its extension to `.md.bak`. To recover it, move the backup to its original location under `EVR Memory` and remove the `.bak` suffix when the original filename is free. If Obsidian changed a note after EVR loaded it, use **Review latest note** before retrying.

The settings database upgrades to schema 6 while preserving the saved LM Studio connection, vault selection, response preferences, and folder routines. Back up `evr-settings.sqlite3` with EVR closed and verify the copy's hash before upgrading. Use a copy of the matching pre-upgrade database in an isolated account when testing an older build. The previous graph workspace build expects schema 5.

### Automatic chat learning

Enable **Learn automatically from Chat in this vault** under **Settings → Obsidian vault**. EVR asks the selected local model whether an eligible completed chat statement is a lasting preference, a reusable workflow, or something to skip. If the model chooses to remember it, EVR saves the statement verbatim as a managed note. The check handles one short statement at a time. Use ordinary Chat for the test, with no attachment or assessment.

Open **Menu → History** or choose **View learning history** in Obsidian vault settings. History shows the latest 40 outcomes for the selected vault and can filter saved, skipped, and failed or interrupted decisions. The database records the model, action, and note reference. Read saved facts in Memory. EVR reserves a decision before writing the note, so a retry can recognize a previously handled statement. If a write was interrupted, History checks whether the matching note exists and reports an unconfirmed outcome when it cannot verify the write.

## Folder routines

In **Settings → Routines**, enter a name, choose a folder, and review the full path. **Approve routine** stores the name, folder path, and approval in local settings. Saved routines appear after restart. **Revoke approval** keeps the routine visible and marks its approval as revoked. Use **Approve again** to approve that saved path explicitly. To teach a different folder, choose it and use a new routine name.

Choose **Run** beside an approved routine to open its saved folder in File Explorer. EVR checks the current approval and folder location every time. If a folder moves or the saved path points somewhere else, restore the original location or teach a new routine. **Revoke approval** removes Run until you explicitly approve that saved path again.

Use **Add checklist** or **Replace checklist** to choose a Markdown note from the connected Obsidian vault. Review the full folder and note paths in the confirmation and choose **Approve checklist**. Obsidian must already know the vault. **Run** verifies both locations, then requests the folder in File Explorer and the checklist in a new Obsidian tab. If the vault is disconnected or the note is missing, EVR stops before requesting either app. Editing the checklist contents keeps the path approval. Replacing the checklist path requires a new confirmation.

## Read-only diagnostics

Open **Settings → Diagnostics → Run diagnostics** to check EVR’s saved settings, LM Studio’s loaded chat models, the selected vault, and the Graphify export. The results describe the saved configuration at the time of the check. Save any intended settings changes before running it again.

EVR opens the settings database read-only, checks the selected vault with the existing memory rules, and makes a bounded local model-list request. A loaded model result confirms that the model appears in the list. Use a regular chat message to verify generation. The report omits note contents, vault paths, model IDs, and credentials.

Review buttons open or focus the relevant settings controls. You choose which changes to make. The report clears when Settings closes. `src-tauri/src/diagnostics.rs` owns the checks and suggested next steps. `src/diagnostics.ts` displays the report.

When diagnostics observes the same saved-model issue or Graphify rebuild recommendation again after a confirmed recovery, choose **Review EVR improvement** on the finding. The review shows what EVR observed and a specific change you could make to the app. History lives in memory until EVR quits. Checking a different saved model, port, or vault starts a new history for that check. A failed model-list request or an unreadable export leaves the outcome unknown. The checks and suggestions use no chat tokens.

## Project layout

- `index.html` and `src/` contain the interface.
- `src/chat.ts` displays the latest exchange in memory and handles streaming and Stop. `src/connection-settings.ts` controls the settings dialog and the saved model and port shown in the header.
- `src-tauri/` contains Rust commands, Tauri permissions, and Windows packaging configuration.
- `package.json` supplies the packaged app version. The desktop app reads that version at runtime.
- `CHANGELOG.md` tracks changes under Unreleased until a release is verified.

Keep both lockfiles in Git. Store personal vaults, live app data, and credentials outside the repository.
