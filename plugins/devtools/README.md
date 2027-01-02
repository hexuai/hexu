# DevTools

DevTools adds local debugging and persistent Python or JavaScript evaluation to agent sessions that support plugin tools. Both capabilities start disabled. Open **DevTools** and enable **DAP Debugger** or **Persistent Eval Kernel** for the selected host. Adapters and cells run with the daemon account's filesystem and network access.

## Debug a program

1. Install an adapter on the daemon host. Configure its executable in DevTools if it is outside the host's PATH.
2. Call `dap_launch` with the adapter and program. Pass initial breakpoints with the launch so the program can stop on its first run. Use `launchArgs` for adapter-specific options such as `stopOnEntry`.
3. Use `dap_sessions` to find the session ID and stopped thread. Use `dap_stack` to find a frame and `dap_variables` to read scopes or expand a reference. Use `dap_evaluate` to evaluate in a frame, `dap_step` to step, and `dap_continue` to resume.
4. Use `dap_breakpoint` to replace a file's breakpoints or clear them with an empty list. Use `dap_disconnect` or **Terminate** to end the debug session.

LLDB, debugpy and custom adapters use Content-Length DAP frames over stdio. Delve uses the same frames over a short-lived loopback connection established with `dlv dap --client-addr`. Custom arguments are passed individually, from a JSON array. Adapters that require a terminal launched by the client are unsupported.

## Evaluate a cell

Call `kernel_eval` with `language: "python"` (default) or `language: "js"` and a `code` string. The kernel keeps Python module globals or JavaScript script globals for that language and agent session. Python returns the final expression's representation. JavaScript returns the script completion value and waits for a returned promise. Each reply includes captured language-level stdout and stderr and any evaluation error. Text streams are capped at 16,384 characters each.

Pass `reset: true` to start fresh before evaluating. Use `kernel_status` to list kernels and `kernel_reset` or **Reset** to discard their state. A canceled or timed-out evaluation ends the worker and clears its state. A cell can lower the configured timeout with `timeoutMs`.

Closing an agent session, disabling a capability, or unloading the plugin stops its workers. On Unix the plugin signals the subprocess group, including descendants that stay in that group. The activity view records tool names and outcomes in memory.

## Test

With Python 3 and Bun on PATH, run these commands from this directory.

```sh
bun add --no-save @getpaseo/plugin@0.23.3 zod@4.6.7
bun test ./tests
```

The fake adapter exercises the framed stdio transport without installing a debugger.
