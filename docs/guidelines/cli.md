# Command-line contracts

Apply [Command Line Interface Guidelines](https://clig.dev/) and [CLI Spec](https://clispec.dev/) to user-facing tools. Preserve documented behavior for existing callers. Describe compatibility exceptions explicitly in the command schema.

- Derive parsing, help, examples and offline `schema` from one command catalog. List complete command paths, argument types, effects, outputs and stable error kinds with exit codes. Validate the emitted schema against [v0.3](https://clispec.dev/schema/v0.3.json).
- Support `--help`, `--version` and global `--output` / `-o` before the command. Prefer text in a terminal and JSON in a pipe. Keep data on stdout. Send progress and actionable errors to stderr. End structured failures with the declared error envelope.
- Bound collections, allow field selection and expose continuation metadata. Declare streams and opaque bytes separately. Keep prompts and terminal codes out of automation.
- Check authority at dispatch. Refuse missing confirmation without a terminal. State retry semantics, handle interruption and never replay an uncertain write. Keep credentials out of arguments, logs and errors.

Test help and schema with an empty home and no daemon. Cover invalid flags, pipes, exit codes, paging, unsupported operations and timeouts. Exercise state changes only against disposable targets.
