# Engineering Records

Open **Engineering Records** under **Tools** and select a workspace. Browse the store tabs or use **Search all records** to find text across ADRs, RFCs, PRDs and reports. Open a record to read its Markdown or change its status.

Records live in `docs/adrs/`, `docs/rfcs/`, `docs/prds/` and `docs/reports/` at the workspace root. The browser includes Markdown files in these directories and their subdirectories and reads status from each document. New records use the next number above the highest existing number and receive a link in the store's `README.md`.

- ADRs require a nonempty `## Consequences` section. A superseded ADR names an existing replacement by number.
- Planned PRDs require Problem, Goals, Non-goals, Dependencies, Implementation, Failure modes and Acceptance criteria sections. Acceptance criteria use Markdown task boxes.
- Reports can hold runbooks, investigations and incident write-ups.

Agent tools use the active workspace. Use `records_open` to get a record revision before updating its body, changing its status or renaming its slug. Rename keeps the number and updates links in the store index. On conflict, reopen the record and reconcile the newer content.

Records serializes writes for each workspace directory and checks the document revision before committing. A pending write journal lets the next call finish an interrupted transaction when the affected files still match. If the daemon leaves a lock after terminating, remove the corresponding `.lock` from the plugin data directory only after confirming the writer has stopped. If recovery reports an external edit, reconcile the affected files against the journal before retrying.
