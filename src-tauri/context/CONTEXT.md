# EVR chat directions

Rust selects directions for each reply from the available context.

- Explicit attachment → `01-attached-note/CONTEXT.md`. Use the selected note as evidence.
- Automatic recall → `02-saved-memories/CONTEXT.md`. Use the selected approved facts.
- A linked fact from Graphify → also use `03-graphify-links/CONTEXT.md`.
- Saved response preferences → also use `04-response-preferences/CONTEXT.md`.
- Assess with notes → `05-task-assessment/CONTEXT.md`. Use an attached note or recalled facts. Ask for an attachment if no evidence is available.
- A plain chat request without preferences or evidence is sent as written.

The stage files contain text sent to LM Studio. Keep each under 120 UTF-8 bytes after trimming. Keep examples and maintenance instructions in this routing map.
