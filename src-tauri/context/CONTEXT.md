# EVR chat directions

Rust selects directions for each reply from the available context.

- Explicit attachment → `01-attached-note/CONTEXT.md`. Use the selected note as evidence.
- Automatic recall → `02-saved-memories/CONTEXT.md`. Use the selected approved facts.
- A linked fact from Graphify → also use `03-graphify-links/CONTEXT.md`.
- Saved response preferences → also use `04-response-preferences/CONTEXT.md`.
- Assess with notes → `05-task-assessment/CONTEXT.md`. Use an attached note or recalled facts. Ask for an attachment if no evidence is available.
- Standalone reply revision → `07-previous-reply/CONTEXT.md`. Use up to 4 KiB of the latest completed reply's visible text. The revision uses that text in place of automatic recall. Explicit attachments and assessments keep their own routing.
- Standalone follow-up question → `08-follow-up/CONTEXT.md`. Answer from the same bounded previous-reply text used for rewrites. Ask for clarification when that context is insufficient.
- A plain chat request without preferences or evidence is sent as written.
- A likely lasting reply preference without a phrase match can trigger a separate check using `06-preference-review/CONTEXT.md`. Send only the current user message to that check, using the same model as the completed reply.

The reply directions contain text sent to LM Studio. Keep each reply direction under 120 UTF-8 bytes after trimming. The separate preference review direction describes its own classification task and stays outside the reply prompt. Keep examples and maintenance instructions in this routing map.
