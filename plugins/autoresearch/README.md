# Autoresearch

Measure committed changes against a baseline and keep a record of every result.

![Autoresearch showing baseline and best metrics above the experiment ledger](assets/screenshot-ledger.png)

1. Open **Autoresearch** in a Git workspace. Save a goal, command, extraction rule, direction, and iteration budget. For a regex, use the first capture group for the scalar. For JSON, print one JSON object with a numeric property matching the key.
2. Run the baseline on workspace HEAD. The benchmark command runs with the host user's permissions from a temporary detached checkout. Give it a trusted command and use commits you trust. Each benchmark has a five-minute timeout and a 1 MiB limit per output stream.
3. Ask an agent to implement one hypothesis per commit and submit each commit with `autoresearch_record`. A candidate must be a direct child of the current best commit. The agent can use `autoresearch_start` to run the configured baseline.
4. Continue from the best commit. An equal or worse score records **revert**. A failed command or missing metric records **error**. The plugin discards its benchmark checkout after each result. Choose which commits to integrate into your branch.
5. Read results with **Refresh** or `autoresearch_status`. Open a ledger row for its commit, duration, and output tails. Use `autoresearch_ledger` with a zero-based offset to page through the current run. Stop accepting candidates with **Stop run** or `autoresearch_stop`.

Each workspace has a private append-only JSONL file in the plugin data directory. It stores configuration and run boundaries alongside all iteration entries. The baseline is iteration 0. Delta is measured against the preceding best metric. A new baseline starts a fresh view and retains prior runs in the file.
