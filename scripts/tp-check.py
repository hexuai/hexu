#!/usr/bin/env python3
"""Checks that a built tp keeps to clig.dev and clispec.dev, with a home and prefix of its own."""

import functools
import hashlib
import http.server
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import threading
from pathlib import Path


def release(folder: Path, name: str, extra: dict[str, str] | None = None) -> str:
    """Packs a release whose paseo, tpui and menu entry only have their names."""
    files = folder / name
    files.mkdir(parents=True)
    for file in ("paseo", "tpui", "tpui.png"):
        (files / file).write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        (files / file).chmod(0o755)
    for file, text in (extra or {}).items():
        (files / file).write_text(text, encoding="utf-8")
    (files / "tpui.desktop").write_text("[Desktop Entry]\nExec=tpui\nIcon=tpui\n", encoding="utf-8")
    tarball = folder / f"{name}.tar.gz"
    with tarfile.open(tarball, "w:gz") as archive:
        archive.add(files, arcname=name)
    digest = hashlib.sha256(tarball.read_bytes()).hexdigest()
    Path(f"{tarball}.sha256").write_text(f"{digest}  {tarball.name}\n", encoding="utf-8")
    return str(tarball)


def check_transcribe(folder: Path, run, fails) -> None:
    """A release's transcribe.json makes tp fetch that library, and only with its checksum."""
    library = folder / "upstream" / "libtranscribe.so"
    library.parent.mkdir(parents=True)
    library.write_text("library", encoding="utf-8")
    served = folder / "served"
    served.mkdir()
    with tarfile.open(served / "library.tar.gz", "w:gz") as archive:
        archive.add(library.parent, arcname="build")
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(served))
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}/library.tar.gz"
        digest = hashlib.sha256((served / "library.tar.gz").read_bytes()).hexdigest()

        def manifest(sha256: str) -> dict:
            return {"transcribe.json": json.dumps({"version": "1", "url": url, "sha256": sha256})}

        fails("checksum", "install", release(folder, "bad-library", manifest("0" * 64)))
        done = run("install", release(folder, "good-library", manifest(digest)))
        assert done.returncode == 0, done
        installed = folder.parent / "opt" / "turbopaseo" / "current" / "transcribe"
        assert (installed / "libtranscribe.so").read_text(encoding="utf-8") == "library"
        assert run("remove").returncode == 0
        server.shutdown()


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
            "PASEO_HOME": str(Path(root) / "daemon home"),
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
        assert data("doctor")["home"] == env["PASEO_HOME"]
        assert data("releases")["items"] == []
        assert data("prune", "--dry-run")["changed"] is False
        fails("not_found", "rollback")
        fails("usage", "status", "--follow")
        fails("usage", "logs", "--lines=abc")
        fails("not_found", "logs")
        home = Path(env["PASEO_HOME"])
        home.mkdir()
        (home / "config.json").write_text(
            json.dumps({"log": {"file": {"path": "custom.log"}}}), encoding="utf-8"
        )
        (home / "custom.log").write_bytes(b"first\nsecond\nthird")
        assert data("logs", "--lines", "2")["text"] == "second\nthird"
        assert data("logs", "--lines=0")["text"] == ""
        assert data("remove")["changed"] is False
        assert data("config", "set", "memory", "3g")["changed"] is True
        assert data("config", "--json", "set", "memory", "3G")["changed"] is False
        assert run("-o", "text", "config", "get", "memory").stdout == "3G\n"
        assert data("config", "get", "cpu")["value"] == "95%"
        for value in ("50%", "100%", "2.5", "none"):
            assert data("config", "set", "cpu", value)["value"] == value
        for value in ("0%", "101%", "0.05", "8G"):
            fails("usage", "config", "set", "cpu", value)
        assert data("config", "unset", "cpu")["value"] == "95%"
        assert data("config", "get", "tmp-mount")["value"] == "none"
        fails("usage", "config", "set", "tmp-mount", "relative/path")
        assert data("config", "set", "tmp-mount", "tmpfs")["value"] == "tmpfs"
        assert data("config", "set", "tmp-mount", "/mnt/paseo tmp")["value"] == "/mnt/paseo tmp"
        assert data("config", "unset", "tmp-mount")["value"] == "none"
        for name in ("cache-mount", "var-tmp-mount"):
            assert data("config", "get", name)["value"] == "none"
            fails("usage", "config", "set", name, "relative/path")
            assert data("config", "set", name, "/mnt/paseo tmp")["value"] == "/mnt/paseo tmp"
            assert data("config", "unset", name)["value"] == "none"
        assert data("config", "get", "ugit")["value"] == "auto"
        fails("usage", "config", "set", "ugit", "maybe")
        (home / "config.json").write_text(
            json.dumps({"daemon": {"git": {"useUgit": False}}}), encoding="utf-8"
        )
        assert data("config", "get", "ugit", "--home", str(home))["value"] == "false"
        assert data("config", "unset", "memory")["value"] == "80%"
        assert data("config", "get", "worktrees-root")["value"] == "auto"
        fails("usage", "config", "set", "worktrees-root", " ")
        (home / "config.json").write_text(
            json.dumps({"worktrees": {"root": "/mnt/paseo xfs/worktrees"}}), encoding="utf-8"
        )
        assert data("config", "get", "worktrees-root")["value"] == "/mnt/paseo xfs/worktrees"
        assert os.listdir(Path(root) / "turbopaseo") == ["config.json"], "a draft stays"
        (Path(root) / "turbopaseo" / "config.json").write_text("{")
        fails("parse", "config")

        if os.name == "posix":
            check_transcribe(Path(root) / "transcribe", run, fails)
            (Path(root) / "turbopaseo" / "config.json").unlink()
            opt, links = Path(root) / "opt" / "turbopaseo", Path(root) / "bin"
            for name in ("paseo-1", "paseo-2"):
                done = run("install", release(Path(root) / "built", name))
                assert done.returncode == 0, done
                assert os.readlink(opt / "current") == name
                for command in ("paseo", "tpui"):
                    assert os.readlink(links / command) == str(opt / "current" / command)
            assert (opt / "previous").read_text() == "paseo-1\n"
            assert run("rollback").returncode == 0
            assert os.readlink(opt / "current") == "paseo-1"
            assert sorted(os.listdir(links)) == ["paseo", "tpui"], "a draft stays"
            assert sorted(os.listdir(opt)) == [
                "current",
                "paseo-1",
                "paseo-2",
                "previous",
                "release",
            ]
    print("tp-check: passed")


main()
