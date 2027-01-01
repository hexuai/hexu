# Secrets Vault: experimental plugin design

**Status:** Paused proposal; **ID:** `secrets`; **Display:** Secrets Vault; **Default:** Disabled. Paused plugin + native `hexu-ui` vault broker design and Maci's narrowed pickup scope.

## Next pickup scope (decided by Maci)

Narrower first slice instead of full encrypted vault below:
- **Goal:** Save an LLM API key so agents can run `curl` without seeing it, via small local proxy for approved addresses only, w/ streaming and 1 time-limited approval/agent.
- **Out of scope:** Signed requests, client certs, vault encryption.

## 1. Original proposal architecture

**Keep plaintext inside trusted native vault broker.** `secrets` (TS server plugin) coordinates requests/returns permitted results without seeing secrets:
`Agent/LLM(handle+op)` → `secrets` (metadata-only sub/RPC) → `Native hexu-ui Rust broker` (masked dialogs, OS keychain+encrypted vault, policy/audit, authenticated HTTPS) → `Approved service`.

Longer term: dedicated native helper launched by hexu-ui over private IPC, no compiled plugins, no general crash recorder; owns secret entry, decryption, network execution.

### Repository integration

- **`plugins/secrets/`:** `hexu-plugin.json` (or `paseo-plugin.json` for Paseo backend compatibility), `index.server.ts`, `shared/contracts.ts`, `server/`. Server-only (omit `index.client.tsx` so no compiled UI handles credentials; OS integration in Rust).
- **Tools/UI:** Manager's `agent.open.before`+`defineAgentTool` (respects provider capabilities/disabled tools); Manager's live sub/reply w/ stronger session binding; Rust integration like Computer Use (Porffor-independent).
- **Deps/packaging:** Node built-ins, local modules, `@getpaseo/plugin`, `@getpaseo/plugin/server`, `zod`; auto staging + `scripts/bundled-plugins.test.ts`.
- **Installer finding:** `hexu/plugins.ts` & `src/hexu/src/plugins.rs` default most newly seeded plugins enabled; add explicit disabled defaults for `secrets` in both, preserving user choices.

## 2. Zero-exposure workflows

### Adding and rotating secrets

Direct (**Settings→Plugins→Secrets Vault→Add secret**) & agent-assisted (`secrets_request`: suggested name/purpose/service) share 1 native dialog (agent, workspace, destination, proposed permissions; masked input+confirm). Agent gets only handle (e.g. `secret://stripe-test`), scope, availability; handles are IDs, never auth tokens. Updates require explicit confirmation, never reveal/prefill values; rotation invalidates approvals. **No `secrets_get`, reveal, export-to-chat, or arbitrary plaintext RPC.**

### Importing `.env`

Native picker selects local file; broker parses directly, shows var names only, imports selected after confirmation. Reject symlinks, oversized files, shell eval, var expansion. Leave source untouched; warn filesystem-access agents may still read it.

### Using secrets over HTTP

`secrets_http` takes handle + predefined op (e.g. `stripe.balance`→`GET https://api.stripe.com/v1/balance`, broker injects Bearer header immediately before sending; [Stripe Bearer auth](https://docs.stripe.com/api/authentication)). Enforce ([OWASP SSRF](https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html)):
- Exact normalized HTTPS host/port/method/path; cert verification, validated DNS, connect to validated IP.
- No redirects, arbitrary proxies, private IPs, user-controlled auth headers, credential-bearing URLs.
- Bounded response sizes, deadlines, op-specific output schemas.
- **Never return arbitrary bodies/headers/errors** (allowed services may echo credentials); extract approved fields + scrub secrets (defense in depth).

### Scoped command execution

`secrets_exec`: later phase (visibly weaker mode); explicit approval of executable, args, cwd, env mapping, network; prefer fixed profiles w/ constrained args/clean env; inject only into child; scrub stdout/stderr (raw, Base64, Base64URL, URL-encoded across chunks); disable shell interpolation, terminal recording, unrestricted children. **Arbitrary exec cannot guarantee zero exposure** (programs can transform/write/exfiltrate; env vars risk process inspection). Prefer Git askpass/SSH signing helpers; else short-lived `0600` files in private dirs w/ cleanup+crash recovery.

## 3. Storage and access policy (original proposal)

*(Vault encryption out of scope for pickup slice; kept for reference.)*
- **Master key/crypto:** Random 256-bit key in Linux Secret Service, macOS Keychain, or Windows Credential Manager; [XChaCha20-Poly1305](https://doc.libsodium.org/secret-key_cryptography/aead/chacha20-poly1305/xchacha20-poly1305_construction) AEAD+fresh random nonces via established lib; headless Linux unlocks via explicit passphrase+[Argon2id](https://www.rfc-editor.org/rfc/rfc9106.html) (stored salt/params), else locked.
- **Storage:** `session::state_dir()/secrets-vault/` partitioned by daemon ID; single writer, encrypted versioned envelope, `session::write_private`, `0700` dir, `0600` files (enforce equivalent Windows ACLs). Encrypt names/policies/metadata w/ values; authenticate schema+vault ID; reject unexpected versions without overwriting.
- **Lifecycle/recovery:** Lock on idle/disconnect/suspend/disable/user action; zeroize temp buffers; fail closed on missing keys, auth failure, unsupported schema without overwriting.

### Per-secret policy

Workspace-scoped default (daemon ID+workspace ID); global needs explicit per-workspace grants; exact allowed ops/destinations; per-use approval default (or time-limited/agent per pickup); create/modify/expire/rotate timestamps. Derive caller from `AgentToolContext.agent`, never agent-supplied workspace ID.

### Audit

Record timestamp, actor, workspace, opaque secret ID, op, destination, approval, outcome (never values, payloads, bodies, or command output). Keyed hash chain+independent checkpoint (tamper/truncation detection); persist auth before dispatch; fail closed on audit failure.

## 4. Experimental gating and native safety

Add `experimental_secrets_vault: bool` (default `false`) to `AppConfig`; register in `EXPERIMENTAL_FEATURES` (`native/hexu-ui/src/ui/settings.rs`) for reset-all/count/invalidation; add search+Plugins detail view. `SettingsLevel::Experimental` gates discoverability; flag, daemon plugin enablement, trusted local connection, unlocked vault independently gate use. Use `state.features().plugin_subscriptions`+versioned contract (no TP wire changes expected).

### Approval protocol

Extend `plugins/manager/server/ui-request.ts`: 1 authorized local hexu-ui subscriber bound to account/session (match local `server-id` per `native/hexu-ui/src/manager/bundle.rs`; loopback URL insufficient); fresh single-use request ID, op digest, policy revision, short deadline; native human approval only (Manager/YOLO/generic permission replies cannot approve); cancel on disconnect/timeout/unload/agent cancel; never replay.

### Preventing accidental disclosure

- `native/hexu-ui/src/ui/widgets.rs` password-field behavior, `Palette`, accessible `widget_info`, focus/hover, `confirm_dialog` double-click protection.
- Keep plaintext out of `AppState`, serialized settings, undo history, accessibility values, and plugin events; exclude secret-bearing values from panic payloads (`native/hexu-ui/src/crash.rs`), logs, telemetry, and bug-report attachments (`native/hexu-ui/src/redact.rs` heuristics insufficient; fixed diagnostic codes).
- Suspend clipboard sync pre-entry through focus restore; block pending clipboard reads from publishing pasted secrets; block Computer Use, dictation, automated screenshots during sensitive dialogs.
- **Manager snapshot boundary:** keep `buildContextSnapshot` strictly allowlisted and `build_ui_state_snapshot` free of vault data (at most enabled/locked).

### Security boundary

Vault guarantees its tools never return credentials to the model. Unrestricted desktop-user agents can still read files, clipboard, or unlocked keychain ([Secret Service permits sharing unlocked items across apps](https://specifications.freedesktop.org/secret-service/latest/unlocking.html)). Malicious-agent defense needs OS-enforced isolation from broker/keychain/desktop (hexu-ui microVM jobs do not automatically isolate ordinary daemon agents).

## 5. Verification gate for future implementation

Synthetic canary credentials only; verify absence from model requests, tool results, daemon traffic, Manager snapshots, logs, crash reports, screenshots, persisted UI state. Test malicious echoes, redirects, wrong-workspace access, replay, disconnects, corrupted storage, interrupted writes on isolated `PASEO_HOME`/ports.

## 6. Original design decisions

- **Identity/trust:** ID/display name in opening metadata; native isolated broker, local hexu-ui only; Linux desktop first.
- **Initial slice (revised):** See [Next pickup scope](#next-pickup-scope-decided-by-maci).
- **Arbitrary exec:** Excluded from zero-exposure guarantee.
