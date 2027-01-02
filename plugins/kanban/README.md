# Kanban

Open **Kanban** under **Tools** and select a workspace. Add a card to Backlog, then claim it when its dependencies are complete. Open **Details** to move the card or work through its subtasks. Moving a card to Backlog releases its claim. The board refreshes every five seconds.

Agent tools operate on the agent's workspace and attribute claims, work notes and costs to its agent ID. The board uses the assignee entered in **Assignee for card actions**, or `Workspace user` when the field is empty. Review the active assignee before moving work on behalf of someone else.

Call `kanban_list` to get card IDs, revisions, status and cost totals. Every card mutation requires its last observed revision. On conflict, refresh the card and decide whether the change still applies. `kanban_cost` accepts tokens, USD millionths and a unique entry key per card. The board sums explicit cost entries.

Board data lives in the plugin data directory, one JSON file per workspace ID. Each snapshot has a format version and board revision. A writer locks the snapshot, checks the card revision and atomically replaces the file. If a daemon terminates during a write and leaves a `.lock` file, remove that lock only after confirming the writer has stopped.
