import { expect, test } from "bun:test";
import { help, pairArgs, parse, schema } from "./cli.ts";

test("pair is discoverable and warns before exposing credentials", () => {
  expect(help(["pair"], "/prefix")).toContain("Anyone with the QR code or link");
  expect(JSON.stringify(schema(["pair"], "test"))).toContain("connectionUri");
});

test("pair leaves target selection and relay settings alone by default", () => {
  const { command, args } = parse(["pair"]);
  expect(command).toBe("pair");
  expect(pairArgs(args, "text")).toEqual(["pair"]);
});

test("pair passes an explicit home verbatim and only enables relay on request", () => {
  const { args } = parse(["pair", "--home", "/home/a b", "--relay"]);
  expect(pairArgs(args, "text")).toEqual(["pair", "--home", "/home/a b", "--relay"]);
});

test("pair forwards a host without adding a default home and supports JSON", () => {
  const { args } = parse(["--host", "localhost:6779", "pair"]);
  expect(pairArgs(args, "json")).toEqual(["pair", "--host", "localhost:6779", "--json"]);
});

test("pair rejects ambiguous targets, extra arguments and unrelated flags", () => {
  expect(() => parse(["pair", "--host", "a", "--home", "b"])).toThrow("choose either");
  expect(() => parse(["pair", "a"])).toThrow("unexpected argument");
  expect(() => parse(["pair", "--force"])).toThrow("takes no --force");
});
