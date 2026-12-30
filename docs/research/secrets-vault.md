# Secrets Vault: experimental plugin design

**Status:** Paused proposal  
**Proposed ID:** `paseo-secrets`  
**Display name:** Secrets Vault  
**Default:** Disabled

This research document records the paused design proposal for an experimental Secrets Vault plugin and native TPUI vault broker, along with the narrowed pickup scope decided by Maci before work was paused.

## Next pickup scope (decided by Maci)

When work resumes, target a narrower, simpler first slice instead of the full encrypted vault design below:

- **Goal:** Save an LLM API key and let an agent use `curl` with it without seeing the key, through a small local proxy for approved addresses only, with streaming and one approval per agent for a limited time.
- **Explicitly out of scope:** Signed requests, client certificates, and encryption inside the vault.

## 1. Original proposal architecture

**Keep plaintext entirely inside a trusted native vault broker.** The Paseo plugin coordinates requests and returns permitted results. It never receives secret values.

```text
Agent / LLM
    |  Handle + requested operation
    v
paseo-secrets (TypeScript server plugin)
    |  Metadata-only subscription and RPC
    v
Native TPUI vault broker (Rust)
    |-- Masked entry and approval dialogs
    |-- OS keychain + encrypted vault
    |-- Policy enforcement + audit
    +-- Authenticated HTTPS request
              |
              v
        Approved service
```

Longer term, prefer a dedicated native helper process launched by TPUI with private IPC, no compiled plugins loaded, and no general-purpose crash recorder. The helper owns secret entry, decryption, and network execution.

### Repository integration

| Component | Proposed design |
| --- | --- |
| `plugins/paseo-secrets/` | `paseo-plugin.json`, `index.server.ts`, `shared/contracts.ts`, `server/` |
| Agent tools | Manager's `agent.open.before` pattern with `defineAgentTool`, respecting provider capabilities and disabled tools |
| UI bridge | Manager's live subscription/reply pattern with stronger session binding |
| Native UI | Dedicated Rust integration following Computer Use, independent of Porffor |
| Dependencies | Node built-ins, local modules, `@getpaseo/plugin`, `@getpaseo/plugin/server`, `zod` |
| Packaging | Existing automatic plugin staging plus `scripts/bundled-plugins.test.ts` coverage |

A server-only plugin is supported. Omit `index.client.tsx` so there is no compiled UI handling credentials. Keep native OS integration in Rust.

**Installer finding:** Both `tp/plugins.ts` and `src/tp/src/plugins.rs` default most newly seeded plugins to enabled. Add explicit disabled defaults for `paseo-secrets` in both, preserving existing user choices.

## 2. Zero-exposure workflows

### Adding and rotating secrets

Two entry points share the same trusted native dialog.

- **Direct:** **Settings -> Plugins -> Secrets Vault -> Add secret**.
- **Agent-assisted:** `secrets_request` supplies a suggested name, intended purpose, and requested service.

The dialog displays the requesting agent, workspace, intended destination, and proposed permissions. The user types or pastes the value into a masked field and confirms storage.

The agent receives only a handle such as `secret://stripe-test`, scope, and availability. Handles are identifiers, never authorization tokens.

Updating requires explicit user confirmation. Existing values are never revealed or prefilled. Rotation invalidates outstanding approvals.

**No `secrets_get`, reveal, export-to-chat, or arbitrary plaintext RPC.**

### Importing `.env`

A native file picker selects a local file. The broker parses it directly, displays variable names only, and imports selected entries after confirmation.

Reject symlinks, oversized files, shell evaluation, and variable expansion. Leave the source untouched and warn that agents with filesystem access may still read it.

### Using secrets over HTTP

`secrets_http` accepts a handle and a predefined operation.

For example, `stripe.balance` authorizes a request to `GET https://api.stripe.com/v1/balance`. The broker injects the Bearer credential immediately before sending. [Stripe supports Bearer authentication](https://docs.stripe.com/api/authentication).

Enforce:

- Exact normalized HTTPS hostname, port, method, and path policy.
- Certificate verification, validated DNS resolution, and connection to the validated address.
- No redirects, arbitrary proxies, private-address destinations, user-controlled authentication headers, or credential-bearing URLs.
- Bounded response sizes, deadlines, and operation-specific output schemas.

These controls follow [OWASP SSRF prevention guidance](https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html).

**Never return arbitrary HTTP response bodies, headers, or error messages.** An allowed service could echo credentials. Extract approved result fields and apply secret scrubbing as defense in depth.

### Scoped command execution

`secrets_exec` belongs in a later phase under a separate, visibly weaker security mode.

- Require explicit approval of the executable, arguments, working directory, environment mapping, and network permissions.
- Prefer fixed executable profiles with constrained arguments and a clean environment.
- Inject credentials only into the child process.
- Scrub stdout and stderr before publication, including raw, Base64, Base64URL, and URL-encoded forms across chunk boundaries.
- Disable shell interpolation, terminal recording, and unrestricted child execution.

**Arbitrary execution cannot guarantee zero exposure.** A program can transform a secret, write it elsewhere, or transmit it independently. Environment variables also carry process-inspection risks.

Prefer dedicated Git askpass or SSH signing helpers. Where unavoidable, use short-lived `0600` credential files in private directories with cleanup on completion and recovery after crashes.

## 3. Storage and access policy (original proposal)

Note: For the next pickup scope above, encryption inside the vault is explicitly out of scope. This section retains the original fuller storage proposal for reference.

| Concern | Original proposal |
| --- | --- |
| Master key | Random 256-bit key in Linux Secret Service, macOS Keychain, or Windows Credential Manager |
| Encryption | XChaCha20-Poly1305 AEAD with fresh random nonces using an established library |
| Location | `session::state_dir()/secrets-vault/`, partitioned by daemon identity |
| Persistence | Single writer, encrypted versioned envelope, `session::write_private`, `0700` directory, and `0600` files. Enforce equivalent Windows ACLs |
| Headless Linux | Explicit passphrase unlock using Argon2id with stored salt and parameters; otherwise remain locked |
| Lifecycle | Lock on idle, disconnect, suspend, feature disable, and explicit user action. Zeroize temporary buffers |
| Recovery | Fail closed on missing keys, authentication failures, or unsupported schemas. Preserve existing data |

Encrypt names, policies, and metadata alongside values. Authenticate schema and vault identity. Reject unexpected versions without overwriting them.

References for the proposed primitives are [XChaCha20-Poly1305](https://doc.libsodium.org/secret-key_cryptography/aead/chacha20-poly1305/xchacha20-poly1305_construction) and [RFC 9106](https://www.rfc-editor.org/rfc/rfc9106.html).

### Per-secret policy

- Workspace-scoped by default, bound to daemon ID and workspace ID.
- Global availability requires explicit grants to individual workspaces.
- Exact allowed operations and destinations.
- Approval on every use by default, or time-limited per-agent approval as scoped in the next pickup plan.
- Creation, modification, expiration, and rotation timestamps.

Derive caller identity from `AgentToolContext.agent`. Never accept an agent-supplied workspace identity as authorization.

### Audit

Record timestamp, actor, workspace, opaque secret ID, operation, destination, approval, and outcome. Exclude values, request payloads, response bodies, and command output.

Use a keyed hash chain with an independently protected checkpoint to detect modification and truncation. Persist authorization before dispatch. Fail closed if audit recording fails.

## 4. Experimental gating and native safety

Add `experimental_secrets_vault: bool` to `AppConfig`, defaulting to `false`. Register it in `EXPERIMENTAL_FEATURES` in `native/tpui/src/ui/settings.rs` so existing reset-all, feature counting, and pane invalidation work. Add search entries and a dedicated Plugins detail view.

`SettingsLevel::Experimental` controls discoverability. The feature flag, daemon plugin enablement, trusted local connection, and unlocked vault independently control actual use.

Use `state.features().plugin_subscriptions` and a versioned plugin contract. No TP wire changes should be necessary.

### Approval protocol

Follow `plugins/paseo-manager/server/ui-request.ts` with additional safeguards:

- Exactly one authorized local TPUI subscriber, bound to account and session.
- Fresh single-use request ID, operation digest, policy revision, and short deadline.
- Native human approval only. Manager actions, YOLO, and generic permission replies cannot approve.
- Cancel on disconnect, timeout, plugin unload, or agent cancellation. Never replay.

Use the existing local `server-id` matching pattern from `native/tpui/src/manager/bundle.rs`. A loopback URL alone is insufficient.

### Preventing accidental disclosure

- Use `native/tpui/src/ui/widgets.rs` password-field behavior, `Palette`, accessible `widget_info`, focus and hover states, and `confirm_dialog` double-click protection.
- Keep plaintext outside general `AppState`, serialized settings, undo history, accessibility values, and plugin events.
- Suspend clipboard synchronization before entry and through focus restoration. Prevent pending clipboard reads from publishing pasted credentials.
- Block Computer Use interaction, dictation, and automated screenshots during sensitive dialogs.
- Use fixed diagnostic codes. Never include secret-bearing values in panic messages, logs, telemetry, or bug-report attachments.

**Manager snapshot boundary:** Keep Manager's `buildContextSnapshot` strictly allowlisted and keep native `build_ui_state_snapshot` free of vault data, exposing at most enabled/locked status.

`native/tpui/src/crash.rs` records panic payloads, and `native/tpui/src/redact.rs` acknowledges heuristic limitations. Prevent sensitive data from entering either pipeline.

### Security boundary

The vault guarantees its own tools never return credentials to the model.

An unrestricted agent running as the desktop user may independently access files, the clipboard, or unlocked keychain items. [Secret Service explicitly permits implementations to share unlocked items across applications](https://specifications.freedesktop.org/secret-service/latest/unlocking.html).

A stronger guarantee against malicious agents requires OS-enforced isolation from the broker, keychain, and desktop. Current TPUI microVM jobs do not automatically isolate ordinary daemon agents.

## 5. Verification gate for future implementation

Use synthetic canary credentials only and verify their absence from captured model requests, tool results, daemon traffic, Manager snapshots, logs, crash reports, screenshots, and persisted UI state. Test malicious response echoes, redirects, wrong-workspace access, replay, disconnects, corrupted storage, and interrupted writes. Run against isolated `PASEO_HOME` and ports.

## 6. Original design decisions

| Decision | Original recommendation |
| --- | --- |
| Plugin identity | `paseo-secrets`, displayed as **Secrets Vault** |
| Trust model | Native isolated broker, local TPUI only |
| Initial integration | Revised to local proxy for approved LLM API addresses with `curl` and streaming (see Next pickup scope) |
| Approval defaults | Revised to one time-limited approval per agent (see Next pickup scope) |
| Arbitrary command execution | Excluded from the zero-exposure guarantee |
| Initial platform | Linux desktop first |
