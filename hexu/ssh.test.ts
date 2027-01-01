import { afterEach, describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parse, schema } from "./cli.ts";
import {
  defaultLocalPortForHost,
  formatSshConnectText,
  formatSshListText,
  isWildcardHostPattern,
  parseRemoteProbeOutput,
  parseSshConfig,
  runSshConnect,
  upsertSshHostRegistration,
  validateSshHost,
  type SshCommandOutput,
  type SshContext,
} from "./ssh.ts";

const tempDirs: string[] = [];

function makeTempDir(prefix: string): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()!;
    rmSync(dir, { recursive: true, force: true });
  }
});

describe("parseSshConfig", () => {
  test("parses concrete Host aliases, skips wildcards and Match blocks, and applies OpenSSH first-match-wins", () => {
    const home = makeTempDir("hexu-ssh-home-");
    const sshDir = join(home, ".ssh");
    const confD = join(sshDir, "config.d");
    mkdirSync(confD, { recursive: true });

    writeFileSync(
      join(confD, "10-prod.conf"),
      [
        "# included prod host",
        "Host prod-api *.internal !excluded.internal",
        "  HostName=10.20.0.5",
        "  User deploy",
        "  Port=2222",
        "  ProxyJump bastion",
        '  IdentityFile "~/.ssh/id_prod"',
      ].join("\n"),
    );

    const mainConfig = join(sshDir, "config");
    writeFileSync(
      mainConfig,
      [
        "Include config.d/*.conf",
        "",
        "Host devbox gpu-box",
        "  HostName 192.168.1.50 # inline comment",
        "  ProxyJump jump.example.com",
        "",
        "Match host *.corp",
        "  User ignored-match-user",
        "",
        "Host devbox",
        "  HostName 192.168.1.99",
        "  User alice",
        "",
        "Host *",
        "  User fallback-user",
        "  Port 2200",
        "  IdentityFile ~/.ssh/id_ed25519",
      ].join("\n"),
    );

    const report = parseSshConfig(mainConfig, home);
    expect(report.exists).toBe(true);
    expect(report.config_path).toBe(mainConfig);
    expect(report.hosts.map((h) => h.alias)).toEqual(["prod-api", "devbox", "gpu-box"]);

    const prod = report.hosts.find((h) => h.alias === "prod-api")!;
    expect(prod.hostname).toBe("10.20.0.5");
    expect(prod.user).toBe("deploy");
    expect(prod.port).toBe(2222);
    expect(prod.proxy_jump).toBe("bastion");
    expect(prod.identity_file).toBe("~/.ssh/id_prod");

    const dev = report.hosts.find((h) => h.alias === "devbox")!;
    // First HostName wins over second Host devbox block.
    expect(dev.hostname).toBe("192.168.1.50");
    // User from second Host devbox block beats Host *.
    expect(dev.user).toBe("alice");
    // Port and IdentityFile inherited from Host *.
    expect(dev.port).toBe(2200);
    expect(dev.identity_file).toBe("~/.ssh/id_ed25519");
    expect(dev.proxy_jump).toBe("jump.example.com");

    const gpu = report.hosts.find((h) => h.alias === "gpu-box")!;
    expect(gpu.user).toBe("fallback-user");
    expect(gpu.port).toBe(2200);

    const formatted = formatSshListText(report);
    expect(formatted).toContain("prod-api");
    expect(formatted).toContain("deploy@10.20.0.5:2222");
    expect(formatted).toContain("via bastion");
  });

  test("handles missing config file and circular Includes safely", () => {
    const home = makeTempDir("hexu-ssh-empty-");
    const missing = parseSshConfig(join(home, ".ssh", "config"), home);
    expect(missing.exists).toBe(false);
    expect(missing.hosts).toEqual([]);
    expect(formatSshListText(missing)).toContain("No SSH config found");

    const sshDir = join(home, ".ssh");
    mkdirSync(sshDir, { recursive: true });
    const a = join(sshDir, "a.conf");
    const b = join(sshDir, "b.conf");
    writeFileSync(a, "Include b.conf\nHost alpha\n  HostName 10.0.0.1\n");
    writeFileSync(b, "Include a.conf\nHost beta\n  HostName 10.0.0.2\n");
    const cyclic = parseSshConfig(a, home);
    expect(cyclic.hosts.map((h) => h.alias)).toEqual(["beta", "alpha"]);
  });

  test("identifies wildcard patterns and rejects unsafe SSH host names", () => {
    expect(isWildcardHostPattern("*")).toBe(true);
    expect(isWildcardHostPattern("web-?.prod")).toBe(true);
    expect(isWildcardHostPattern("!bastion")).toBe(true);
    expect(isWildcardHostPattern("devbox")).toBe(false);

    expect(validateSshHost("devbox")).toBe("devbox");
    expect(validateSshHost("maci@10.0.0.2")).toBe("maci@10.0.0.2");
    expect(() => validateSshHost("-oProxyCommand=id")).toThrow("must not start with");
    expect(() => validateSshHost("bad host")).toThrow("whitespace or control");
  });
});

describe("parseRemoteProbeOutput", () => {
  test("parses running remote daemon with health JSON and custom port", () => {
    const probe = parseRemoteProbeOutput(
      [
        "PASEO_BIN=/home/dev/.local/bin/hexud",
        "HEXU_BIN=/home/dev/.local/bin/hexu",
        "PORT=6770",
        "RUNNING=1",
        "HOSTNAME=gpu-node",
        'HEALTH={"status":"ok","serverId":"srv-remote-1","hostname":"gpu-node.lan"}',
      ].join("\n"),
    );
    expect(probe).toEqual({
      installed: true,
      paseo_bin: "/home/dev/.local/bin/hexud",
      hexu_bin: "/home/dev/.local/bin/hexu",
      running: true,
      remote_port: 6770,
      hostname: "gpu-node.lan",
      server_id: "srv-remote-1",
    });
  });

  test("handles missing daemon gracefully with default port", () => {
    const probe = parseRemoteProbeOutput("PASEO_BIN=\nTP_BIN=\nPORT=\nRUNNING=0\nHOSTNAME=box\nHEALTH=\n");
    expect(probe.installed).toBe(false);
    expect(probe.running).toBe(false);
    expect(probe.remote_port).toBe(6767);
    expect(probe.server_id).toBeNull();
  });
});

describe("runSshConnect", () => {
  function makeFixture(
    sshHandler: (args: string[]) => SshCommandOutput,
    overrides: Partial<SshContext> = {},
  ) {
    const root = makeTempDir("hexu-ssh-connect-");
    const homeDir = join(root, "home");
    const paseoHome = join(root, "paseo");
    const sshDir = join(homeDir, ".ssh");
    mkdirSync(sshDir, { recursive: true });
    mkdirSync(paseoHome, { recursive: true });
    const sshConfigPath = join(sshDir, "config");
    writeFileSync(
      sshConfigPath,
      "Host devbox\n  HostName 10.0.0.42\n  User maci\n  Port 2222\n  ProxyJump bastion\n",
    );
    const sshCalls: string[][] = [];
    const opened: Array<{ hexuUiPath: string; wsUrl: string }> = [];
    const ctx: SshContext = {
      homeDir,
      paseoHome,
      sshConfigPath,
      interactive: true,
      hexuUiPath: "/usr/local/bin/hexu-ui",
      runSsh: (args) => {
        sshCalls.push(args);
        return sshHandler(args);
      },
      checkLocalHealth: async () => ({ ok: false, serverId: null }),
      openHexuUi: (hexuUiPath, wsUrl) => {
        opened.push({ hexuUiPath, wsUrl });
        return true;
      },
      ...overrides,
    };
    return { ctx, sshCalls, opened, paseoHome, sshConfigPath };
  }

  test("establishes forward, registers host in hosts.json, and opens hexu-ui", async () => {
    const { ctx, sshCalls, opened, paseoHome } = makeFixture((args) => {
      if (args.includes("-f") && args.includes("-N")) {
        return { status: 0, stdout: "", stderr: "" };
      }
      return {
        status: 0,
        stdout: [
          "PASEO_BIN=/home/maci/.local/bin/hexud",
          "HEXU_BIN=/home/maci/.local/bin/hexu",
          "PORT=6767",
          "RUNNING=1",
          "HOSTNAME=devbox",
          'HEALTH={"serverId":"srv-devbox","hostname":"devbox"}',
        ].join("\n"),
        stderr: "",
      };
    });

    const report = await runSshConnect(ctx, {
      host: "devbox",
      bootstrap: false,
      noOpen: false,
    });

    const expectedPort = defaultLocalPortForHost("devbox");
    expect(report.host).toBe("devbox");
    expect(report.config_alias).toBe(true);
    expect(report.resolved_hostname).toBe("10.0.0.42");
    expect(report.user).toBe("maci");
    expect(report.ssh_port).toBe(2222);
    expect(report.proxy_jump).toBe("bastion");
    expect(report.local_port).toBe(expectedPort);
    expect(report.remote_port).toBe(6767);
    expect(report.ws_url).toBe(`ws://127.0.0.1:${expectedPort}/ws`);
    expect(report.server_id).toBe("srv-devbox");
    expect(report.bootstrapped).toBe(false);
    expect(report.tunnel_reused).toBe(false);
    expect(report.opened_hexu_ui).toBe(true);
    expect(opened).toEqual([{ hexuUiPath: "/usr/local/bin/hexu-ui", wsUrl: report.ws_url }]);

    // Verify ssh -L forward command uses -- separator before host.
    expect(sshCalls.length).toBe(2);
    expect(sshCalls[1]).toContain(`127.0.0.1:${expectedPort}:127.0.0.1:6767`);
    expect(sshCalls[1]!.slice(-2)).toEqual(["--", "devbox"]);

    // Verify hosts.json registration format matches hexu-ui's discover_external_hosts.
    const hosts = JSON.parse(readFileSync(join(paseoHome, "hosts.json"), "utf8"));
    expect(hosts).toEqual([
      {
        serverId: "srv-devbox",
        label: "devbox (SSH)",
        status: "connected",
        targetDescription: `127.0.0.1:${expectedPort}`,
        sshHost: "devbox",
      },
    ]);

    const text = formatSshConnectText(report);
    expect(text).toContain("devbox (10.0.0.42)");
    expect(text).toContain(`ws://127.0.0.1:${expectedPort}/ws`);
  });

  test("fails with bootstrap hint when hexud is missing and installs/starts when --bootstrap is passed", async () => {
    let installed = false;
    let running = false;
    const { ctx } = makeFixture((args) => {
      if (args.includes("-f") && args.includes("-N")) {
        return { status: 0, stdout: "", stderr: "" };
      }
      const script = args[args.length - 1] ?? "";
      if (script.includes("install.sh")) {
        installed = true;
        return { status: 0, stdout: "installed\n", stderr: "" };
      }
      if (script.includes("hexu start")) {
        running = true;
        return { status: 0, stdout: "started\n", stderr: "" };
      }
      return {
        status: 0,
        stdout: [
          `PASEO_BIN=${installed ? "/home/maci/.local/bin/hexud" : ""}`,
          `HEXU_BIN=${installed ? "/home/maci/.local/bin/hexu" : ""}`,
          "PORT=6767",
          `RUNNING=${running ? "1" : "0"}`,
          "HOSTNAME=devbox",
          running ? 'HEALTH={"serverId":"srv-bootstrapped"}' : "HEALTH=",
        ].join("\n"),
        stderr: "",
      };
    });

    await expect(
      runSshConnect(ctx, { host: "devbox", bootstrap: false, noOpen: true }),
    ).rejects.toThrow("hexud is not installed on devbox");

    const report = await runSshConnect(ctx, {
      host: "devbox",
      bootstrap: true,
      localPort: 17001,
      noOpen: true,
    });
    expect(report.bootstrapped).toBe(true);
    expect(report.remote_installed).toBe(true);
    expect(report.remote_running).toBe(true);
    expect(report.local_port).toBe(17001);
    expect(report.server_id).toBe("srv-bootstrapped");
    expect(report.opened_hexu_ui).toBe(false);
  });

  test("reuses an existing healthy local tunnel and keeps hosts.json idempotent", async () => {
    const { ctx, sshCalls, paseoHome } = makeFixture(
      () => ({
        status: 0,
        stdout: [
          "PASEO_BIN=/usr/local/bin/hexud",
          "HEXU_BIN=",
          "PORT=6767",
          "RUNNING=1",
          "HOSTNAME=devbox",
          'HEALTH={"serverId":"srv-reuse"}',
        ].join("\n"),
        stderr: "",
      }),
      {
        checkLocalHealth: async () => ({ ok: true, serverId: "srv-reuse" }),
      },
    );

    const first = await runSshConnect(ctx, {
      host: "devbox",
      bootstrap: false,
      localPort: 17123,
      noOpen: true,
    });
    expect(first.tunnel_reused).toBe(true);
    expect(sshCalls.length).toBe(1); // Only the probe, no duplicate ssh -f -N.

    const second = upsertSshHostRegistration({
      paseoHome,
      serverId: "srv-reuse",
      label: "devbox (SSH)",
      localPort: 17123,
      sshHost: "devbox",
    });
    expect(second.changed).toBe(false);
  });
});

describe("hexu ssh CLI parsing and schema", () => {
  test("parses hexu ssh flags and exposes ssh in hexu schema", () => {
    const listInv = parse(["ssh", "--list", "--json"]);
    expect(listInv.command).toBe("ssh");
    expect(listInv.args.list).toBe("true");
    expect(listInv.args.host).toBeUndefined();

    const connInv = parse(["ssh", "devbox", "--bootstrap", "--port", "16800", "--remote-port", "6770", "--no-open"]);
    expect(connInv.command).toBe("ssh");
    expect(connInv.args.host).toBe("devbox");
    expect(connInv.args.bootstrap).toBe("true");
    expect(connInv.args.port).toBe("16800");
    expect(connInv.args["remote-port"]).toBe("6770");
    expect(connInv.args["no-open"]).toBe("true");

    const doc = schema(["ssh"]) as { commands: Array<{ name: string; args: Array<{ name: string }> }> };
    expect(doc.commands.length).toBe(1);
    expect(doc.commands[0]!.name).toBe("ssh");
    const argNames = doc.commands[0]!.args.map((a) => a.name);
    expect(argNames).toContain("host");
    expect(argNames).toContain("--list");
    expect(argNames).toContain("--bootstrap");
    expect(argNames).toContain("--port");
    expect(argNames).toContain("--remote-port");
    expect(argNames).toContain("--no-open");
    expect(argNames).toContain("--config");
  });
});
