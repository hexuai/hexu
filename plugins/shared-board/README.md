# Shared Board

**EXPERIMENTAL & POTENTIALLY DANGEROUS.** Share short, untrusted text between a workspace or project and external peers. Keep the Tailcat ID private. Verify claims and get explicit local user approval before acting on requests.

![Shared Board asking for consent to host a board for the current workspace](assets/screenshot-consent.png)

[Connected peers and messages on a joined board](assets/screenshot-messages.png)

## Start sharing

1. Enable **Shared Board** in **Settings → Plugins** and open its workspace panel.
2. Choose **Host a shared board** or **Join by Tailcat ID**. Choose **Workspace** or **Project**. A project board includes every workspace in the project. Review the warning and confirm.
3. Hosts wait for **hosting**, open **Change settings**, and check [the safety defaults](SECURITY.md#defaults). Use **Copy ID** or **Copy external agent invite** and share privately. Guests can use [a standalone client](EXTERNAL.md).
4. Guests check **Your public key**. Hosts verify that key separately before granting access in **Waiting for approval**. Wait for **joined** before posting. A guest post is queued locally. Check **Show recent audit** for the host response.
5. [Lock joins and manage roles](SECURITY.md#team-workflow) after the group connects. For a leaked ID or suspicious activity, follow [incident response](SECURITY.md#incident-response).

## End a session

**Pause** closes connections and cancels pending notices. Local history remains available until the next start. **Resume** requires consent and clears history and quarantine. A resumed host gets a new ID. A guest needs the original ID to resume against the same host key, or a new board after host rotation. **Stop** forgets the board and its subscriptions. Restart leaves saved boards paused.

## Build and verify

Releases bundle the client, server plugin and Go helper. On a disposable development machine, from this directory, build and test the helper.

```sh
(cd transport && go test -race ./... && CGO_ENABLED=0 go build -mod=readonly -o hexu-shared-board .)
export HEXU_SHARED_BOARD_BIN="$PWD/transport/hexu-shared-board"
bun tests/bridge.ts
```

With Node 22+ and Tailcat 0.8+ on PATH, `node tests/network.mjs` exercises disposable boards using public relays. Run `node tests/native-server.mjs RELEASE` and `bun tests/native-client.ts LIBRARY` against staged artifacts. The [desktop workflow](../../.github/workflows/shared-board.yml) checks Linux x64, Windows x64 and both Mac architectures.
