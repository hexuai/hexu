#!/usr/bin/env python3
"""Checks that a built tp keeps to clig.dev and clispec.dev, with a home and prefix of its own."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def main() -> None:
    tp = str(Path(sys.argv[1]).resolve())
    with tempfile.TemporaryDirectory() as root:
        # Nothing listens on port 9, so no command reaches GitHub.
        env = {
            **os.environ,
            "HOME": root,
            "USERPROFILE": root,
            "XDG_CONFIG_HOME": root,
            "TP_PREFIX": root,
            "TP_GITHUB": "http://127.0.0.1:9",
        }

        def run(*args: str) -> subprocess.CompletedProcess[str]:
            done = subprocess.run(
                [tp, *args],
                check=False,
                env=env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=60,
            )
            assert (
                "\033" not in done.stdout + done.stderr
            ), f"{args}: escape codes without a terminal"
            return done

        def data(*args: str) -> dict:
            done = run(*args)
            assert done.returncode == 0, f"{args}: {done}"
            return json.loads(done.stdout)

        schema = data("schema")
        assert not os.listdir(root), "tp schema wrote files"
        codes = {error["kind"]: error["exit_code"] for error in schema["errors"]}
        assert len(set(codes.values())) == len(codes), "two error kinds share an exit code"
        for command in schema["commands"]:
            assert set(command["errors"]) <= set(codes), command["name"]
            topic = run("help", *command["name"].split())
            assert topic.returncode == 0 and "USAGE" in topic.stdout, command["name"]
        assert "schema" in run("--help").stdout
        assert run().stdout == run("--help").stdout == run("help").stdout
        assert [c["name"] for c in data("schema", "config", "set")["commands"]] == ["config set"]

        def fails(kind: str, *args: str) -> dict:
            done = run(*args)
            error = json.loads(done.stderr.splitlines()[-1])["error"]
            assert (error["kind"], done.returncode, done.stdout) == (
                kind,
                codes[kind],
                "",
            ), f"{args}: {done}"
            text = run("-o", "text", *args)
            assert text.returncode == codes[kind] and text.stderr.startswith(
                "tp: "
            ), f"{args}: {text}"
            return error

        assert fails("usage", "statsu")["hint"] == "did you mean: tp status"
        assert (
            fails("usage", "config", "memory", "3G")["hint"]
            == "did you mean: tp config set memory 3G"
        )
        fails("usage", "status", "--bogus")
        fails("usage", "remove", "extra")
        fails("usage", "config", "set", "memory")
        fails("usage", "config", "set", "memory", "10M")
        fails("not_found", "start")
        fails("unavailable", "install")

        assert data("status")["tag"] is None
        assert data("remove")["changed"] is False
        assert data("config", "set", "memory", "3g")["changed"] is True
        assert data("config", "--json", "set", "memory", "3G")["changed"] is False
        assert run("-o", "text", "config", "get", "memory").stdout == "3G\n"
        assert len(data("config")["items"]) == 5
        assert data("config", "unset", "memory")["value"] == "80%"
        (Path(root) / "turbopaseo" / "config.json").write_text("{")
        fails("parse", "config")
    print("tp-check: passed")


main()
