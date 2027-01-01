import { expect, test } from "bun:test";
import { windowsAgentEnv } from "./windows-agents.ts";

test("PowerShell preserves Path order and finds per-user npm and native installs", () => {
  const profile = "C:\\Users\\Ada Lee";
  const env = { Path: "C:\\Tools;C:\\Windows", USERPROFILE: profile, APPDATA: profile + "\\AppData\\Roaming" };
  const bins = [profile + "\\.local\\bin", env.APPDATA + "\\npm"];
  const result = windowsAgentEnv(env, (path) => bins.includes(String(path)));
  expect(result.Path).toBe([env.Path, ...bins].join(";"));
  expect(result.PATH).toBeUndefined();
  expect(result.CODEX_HOME).toBeUndefined();
  expect(result.CLAUDE_CONFIG_DIR).toBeUndefined();
});

test("MSYS drive paths, an alternate home and explicit provider settings", () => {
  const result = windowsAgentEnv({
    MSYSTEM: "UCRT64", HOME: "/d/My Home", USERPROFILE: "C:\\Users\\Ada",
    PATH: "/d/My Home/bin:/c/Windows", CODEX_HOME: "/e/private/config",
    MICROAGENT_CONFIG: "/d/My Home/.microagent/config.toml",
    MICROAGENT_SESSION_DIR: "/e/logs/microagent",
  }, () => true);
  expect(result.PATH?.split(";").slice(0, 2)).toEqual(["D:\\My Home\\bin", "C:\\Windows"]);
  expect(result.HOME).toBe("D:\\My Home");
  expect(result.CODEX_HOME).toBe("E:\\private\\config");
  expect(result.CLAUDE_CONFIG_DIR).toBe("D:\\My Home\\.claude");
  expect(result.MICROAGENT_CONFIG).toBe("D:\\My Home\\.microagent\\config.toml");
  expect(result.MICROAGENT_SESSION_DIR).toBe("E:\\logs\\microagent");
});

test("MSYS maps /home from its own installation and keeps native overrides", () => {
  const result = windowsAgentEnv({
    MSYSTEM: "MINGW64", HOME: "/home/ada", PATH: "D:\\MSYS2\\usr\\bin;C:\\Windows",
    CLAUDE_CONFIG_DIR: "E:\\Private Data",
  }, () => true);
  expect(result.CODEX_HOME).toBe("D:\\MSYS2\\home\\ada\\.codex");
  expect(result.CLAUDE_CONFIG_DIR).toBe("E:\\Private Data");
});

test("unrelated HOME does not displace an existing Windows profile or add relative search paths", () => {
  const result = windowsAgentEnv({ HOME: "D:\\Other", USERPROFILE: "C:\\Users\\Ada", Path: "C:\\Tools", NPM_CONFIG_PREFIX: "local" }, () => true);
  expect(result.CODEX_HOME).toBeUndefined();
  expect(result.Path?.split(";")).not.toContain("local");
});

test("MSYS can pass its own root on a POSIX search path", () => {
  const env = windowsAgentEnv({ PATH: "/c/msys64/usr/bin:/ucrt64/bin", HOME: "/home/ada" }, () => false);
  expect(env.PATH).toBe("C:\\msys64\\usr\\bin;C:\\msys64\\ucrt64\\bin");
  expect(env.HOME).toBe("C:\\msys64\\home\\ada");
});

test("an absent PATH does not add the current working directory", () => {
  const env = windowsAgentEnv({ APPDATA: "C:\\Users\\Ada\\AppData\\Roaming" }, () => true);
  expect(env.PATH).toBe("C:\\Users\\Ada\\AppData\\Roaming\\npm");
});
