import { expect, test } from "bun:test";
import { DESKTOP_IMAGE } from "../plugins/cua-driver/shared/setup.ts";
import { schema } from "./cli.ts";
import { computerUsePrerequisites, computerUseText } from "./computer-use.ts";
import type { ComputerUseHost, Ran } from "./computer-use.ts";

function host(files: string[], answers: Record<string, Partial<Ran>> = {}, change: Partial<ComputerUseHost> = {}): ComputerUseHost {
  return {
    platform: "linux",
    env: { PATH: "/usr/bin" },
    home: "/home/ada",
    exists: (path) => files.includes(path),
    run: (command, args) => ({ code: 1, stdout: "", stderr: "", ...answers[[command, ...args].join(" ")] }),
    ...change,
  };
}

const states = (items: ReturnType<typeof computerUsePrerequisites>) => Object.fromEntries(items.map((item) => [item.id, item.state]));

test("an empty host gets a command for each thing that it can install", () => {
  const items = computerUsePrerequisites(host(["/usr/bin/apt-get"]));
  expect(states(items)).toEqual({ driver: "missing", display: "missing", runtime: "missing", image: "blocked" });
  const text = computerUseText(items).join("\n");
  expect(text).toContain("fix: sudo apt-get install -y podman");
  expect(text).toContain("https://cua.ai/driver/install.sh");
});

test("a ready host has nothing to fix", () => {
  const items = computerUsePrerequisites(
    host(
      ["/home/ada/.local/bin/cua-driver", "/usr/bin/docker"],
      {
        "/home/ada/.local/bin/cua-driver --version": { code: 0, stdout: "cua-driver 0.73.0\n" },
        "docker info": { code: 0 },
        [`docker image inspect ${DESKTOP_IMAGE}`]: { code: 0 },
      },
      { env: { PATH: "/usr/bin", DISPLAY: ":0" } },
    ),
  );
  expect(states(items)).toEqual({ driver: "ok", display: "ok", runtime: "ok", image: "ok" });
  expect(items[0].detail).toBe("Version 0.73.0");
  expect(computerUseText(items).join("\n")).not.toContain("fix:");
});

test("a stopped runtime, a refused user and a missing image differ", () => {
  const stopped = computerUsePrerequisites(host(["/usr/bin/docker"], { "docker info": { stderr: "Cannot connect" } }));
  expect(stopped.find((item) => item.id === "runtime")).toMatchObject({ state: "warning", command: "sudo systemctl enable --now docker" });
  const refused = computerUsePrerequisites(host(["/usr/bin/docker"], { "docker info": { stderr: "permission denied while trying to connect" } }));
  expect(refused.find((item) => item.id === "runtime")?.command).toContain("usermod");
  const noImage = computerUsePrerequisites(host(["/usr/bin/docker"], { "docker info": { code: 0 } }));
  expect(noImage.find((item) => item.id === "image")).toMatchObject({ state: "missing", command: `docker pull ${DESKTOP_IMAGE}` });
});

test("a working Docker wins over a stopped Podman", () => {
  const items = computerUsePrerequisites(host(["/usr/bin/podman", "/usr/bin/docker"], { "docker info": { code: 0 } }));
  expect(items.find((item) => item.id === "runtime")).toMatchObject({ state: "ok", detail: "Docker is running" });
});

test("macOS names the permissions that are not granted", () => {
  const items = computerUsePrerequisites(
    host(["/usr/bin/cua-driver"], {
      "/usr/bin/cua-driver permissions status --json": { code: 0, stdout: '{"accessibility": true, "screen_recording": false}' },
    }, { platform: "darwin" }),
  );
  expect(items.find((item) => item.id === "permissions")).toMatchObject({
    state: "missing",
    command: "cua-driver permissions grant",
    detail: "Grant Screen Recording in System Settings, Privacy & Security.",
  });
});

test("the schema of doctor names the check", () => {
  expect(JSON.stringify(schema(["doctor"]))).toContain("computer_use");
});
