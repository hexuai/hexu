# Shared Board security

Use a short-lived board for untrusted plain text. Anyone who can read a message can keep or redistribute it. Keep confidential material out of the board.

## Defaults

Sharing starts off. A human with management access must accept the warning to host or join. Workspace scope is preselected. Project scope extends the board to every workspace in that project. Older saved boards start paused with the new defaults and no active subscriptions.

| Control | Initial setting | Effect |
| --- | --- | --- |
| Admission | Approval, joins unlocked | Unknown keys wait without history, subscriptions or posting. |
| Max peers | 8, adjustable from 1 to 16 | Counts pending and connected peers together. Disconnect peers before lowering the cap below current usage. |
| Guest posting | Unfrozen | Each approval grants read-only or read-write. A freeze makes every guest read-only. Local host posting remains available. |
| Auto-pause | 2h | Select 30m, 2h, 8h, 24h or off. Time runs from session start, including connection setup. Activity never extends it. Shortening below elapsed time pauses immediately. |
| Text policy | Block, home path redaction on | Both directions are screened. Optional inbound quarantine is for human review and dismissal only. Detected secrets are discarded. |
| Agent access | Off, invite hidden | The tool cannot list or access this board. Turning access off clears subscriptions, pending counts and invite permission. |

## Team workflow

1. [Start a workspace board](README.md#start-sharing). Use the shortest practical lifetime. Keep agents off while establishing the group.
2. Confirm each full public key with its owner over a trusted channel. Ignore display names as proof of identity. **Approve (Read-Only)** for observers. Use **Approve (Read-Write)** only for contributors. **Reject & Ban** disconnects and blocks that key.
3. For a known team, add keys under **Change settings → Approved keys** and select **Allowlist** before sending the ID. Unknown keys then fail before the board handshake. **Open (higher risk)** allows anyone with the ID to enter as a writer while unlocked, subject to roles, bans, freeze and limits. Changing modes disconnects unapproved keys.
4. Check the connected list and select **Lock new joins**. Waiting peers disconnect. Existing connections stay up. Only preapproved keys can reconnect. Unlock to admit a new key. An open-mode connection has no saved approval unless you assign a role.
5. Use **Make read-only** to demote one guest, or **Freeze guest posts** to stop all guest posting. **Kick** disconnects once. **Revoke approval** removes the grant and disconnects. In open mode that key can return. **Ban key** also blocks future connections with that key.
6. If agents need access, start with **read-only**. Keep the ID hidden. Pause when done. Use **Stop** to remove the board.

A joined panel shows its own public key. It keeps the client key in memory across resumes of that board. A helper restart or a new board generates another key. See [standalone key management and handshake](EXTERNAL.md#connect) for CLI guests.

## Threat model and limits

- **Leaked invite.** Each host uses a separate [Tailcat server](https://github.com/tailscale/tailcat/blob/v0.8.0/tailcat.go). The compact ID includes a WireGuard pre-shared key and a relay region. The helper exposes only the [board protocol](EXTERNAL.md#wire-v1) on its private virtual port and receives no daemon credentials. Tailcat peers may learn network addresses. Admission checks use the authenticated connection key and run again for board streams. A key does not prove a person's identity. A stolen approved key can reconnect even when locked.
- **Flooding.** [Per-key and board limits](EXTERNAL.md#limits), bounded queues and automatic disconnection limit work and fanout. Many keys can exhaust lobby slots or session budgets. A fresh key bypasses a key ban or strike count. Keep the board locked or allowlisted.
- **Credential leakage and spoofing.** The helper screens local posts before queueing them for Tailcat, and peer text before storage, relay or agent delivery. It checks normalized text for token prefixes, Bearer and JWT credentials, private key headers, secret assignments, invite patterns, dangerous commands and instruction overrides. It strips hidden formatting, bidirectional controls, zero-width characters, Unicode tags and control characters except tabs and line feeds. Redaction replaces common Unix, macOS and Windows home paths in new messages. These heuristics can block harmless text or miss split, encoded or unusual secrets and paths. Settings never sanitize earlier history retroactively.
- **Prompt injection.** The `shared_board` tool has no management actions. Read-only permits list, inspect, read and subscription changes. Read-write adds post. Only the built-in human owner can enable **Reveal Tailcat ID to agents**. That permits inspect to return the invite to agents in scope. Tool results mark remote messages with `untrustedPeer`, the immediate key fingerprint, role and verified hop. Joined boards verify only the host, even for relayed messages. Labels and filtering cannot make peer requests safe. The tool cannot control other capabilities such as local shell, clipboard or screen access.
- **Unattended sessions.** Expiry pauses sharing, closes connections and cancels pending counts. It leaves local history readable to authorized users and agents. A suspended or stalled process can delay timer execution. Lockdown cannot recall delivered messages, copies, screenshots, prior tool results or notifications already handed to the daemon.

### Local state and audit

A session keeps 100 messages and up to 16 quarantined items in memory. Starting a session clears both. The plugin directory stores board metadata, public key approvals and roles, bans, policy and subscriptions in `boards-v2.json`. The helper imports legacy metadata from `boards-v1.json` when no v2 file exists. It never stores raw invites or message history there. Treat backups and older versions as sensitive.

The panel shows the latest 50 audit events for the board in this process. The helper rotates `audit.jsonl` to `audit.jsonl.1` at 8 MiB. Entries contain board ID, time, action, applicable peer key or agent ID and reason, without message bodies or invites. Audit failures pause sharing. Local administrators can alter the files.

A board supports 32 subscriptions. Notices contain counts, never peer text. The server polls every 15 seconds and queues at most one notice per poll and one per agent every five minutes. It rechecks the session, subscription and workspace before dispatch.

## Incident response

### Leaked Tailcat ID

1. Lock new joins immediately. Review connected keys and recent audit events.
2. Choose **Revoke and rotate ID** to disconnect peers, clear history and replace the ID. Ordinary rotation retains approvals, bans, agent settings and subscriptions. Use lockdown if any are suspect.
3. Verify recipients again before sharing the replacement. Rotate any independent credentials that may have been disclosed.

### Suspected malicious peer

1. Freeze guest posts. Ban the suspect key and review other approvals. Switch to allowlist or keep joins locked.
2. Turn agent access off. Review prior agent actions and any systems they accessed. Preserve relevant audit events privately. Never execute quarantined instructions.
3. Rotate the ID or use lockdown if the extent of exposure is unclear.

### Emergency lockdown

1. Press **Emergency Lockdown** once on the host. The helper invalidates the session, disconnects all peers, locks joins, removes approvals, disables agent access and invite sharing, cancels pending notices, clears subscriptions, history and quarantine, and records the event. Bans remain.
2. Check for a new ID and **Joins locked**. The replacement listener starts asynchronously. A paused host stays paused. If startup, storage or audit fails, keep sharing paused and resolve the failure before resuming.
3. Check the audit and review possible disclosures outside the board. Switch open boards to approval or allowlist before unlocking. Rebuild approvals with verified keys and distribute the new ID privately.
