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
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

PASEO = """#!/bin/sh
case "$1" in --unpack=*) ;; *) exit 1 ;; esac
mkdir "${1#--unpack=}" && cd "${1#--unpack=}" || exit 1
printf '#!/bin/sh\\necho %s\\n' > paseo-tp
chmod 755 paseo-tp
ln -s paseo-tp paseo
printf '{"version":"1.2.3"}' > package.json
"""
# Older releases have the program only as `paseo`.
OLD_PASEO = PASEO.replace("ln -s paseo-tp paseo", "mv paseo-tp paseo")
UI = """#!/bin/sh
[ "$1" = desktop-files ] || exit 1
printf '[Desktop Entry]\\nExec=tpui\\nIcon=tpui\\n' > "$2/tpui.desktop"
: > "$2/tpui.png"
"""


def check_install(tp: str) -> None:
    """Installs and updates from a stand-in for GitHub whose programs are shell scripts."""
    host = Path(tp).name.removeprefix("tp-")
    names = [f"paseo-tp-{host}"] + (["tpui-linux-x64"] if host == "linux-x64" else [])
    files: dict[str, bytes] = {}
    latest = "v1.2.3-1"

    def release(tag: str, *programs: str) -> None:
        for name, program in zip(names, programs):
            digest = hashlib.sha256(program.encode()).hexdigest()
            files[f"/download/{tag}/{name}"] = program.encode()
            files[f"/download/{tag}/{name}.sha256"] = f"{digest}  {name}\n".encode()

    class GitHub(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            path = self.path.removeprefix("/maci0/turbopaseo/releases")
            body = files.get(path, b"")
            self.send_response(302 if path == "/latest" else 200 if path in files else 404)
            if path == "/latest":
                self.send_header("Location", self.path.replace("latest", f"tag/{latest}"))
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, format: str, *args: object) -> None:
            pass

    server = HTTPServer(("127.0.0.1", 0), GitHub)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory() as root:
        env = {
            **os.environ,
            "HOME": root,
            "XDG_CONFIG_HOME": root,
            "TP_PREFIX": root,
            "PASEO_HOME": f"{root}/daemon",
            "TP_GITHUB": f"http://127.0.0.1:{server.server_port}",
        }

        def run(*args: str) -> subprocess.CompletedProcess[str]:
            return subprocess.run(
                [tp, *args], check=False, env=env, capture_output=True, text=True, timeout=60
            )

        def installed() -> tuple[str, bool]:
            paseo = subprocess.run(
                [f"{root}/bin/paseo-tp"], check=True, capture_output=True, text=True, timeout=60
            )
            entry = Path(root) / "share/applications/tpui.desktop"
            assert entry.exists() == (Path(root) / "bin/tpui").exists()
            return paseo.stdout.strip(), entry.exists()

        opt, links = Path(root) / "opt/turbopaseo", Path(root) / "bin"
        links.mkdir()
        other = links / "paseo"
        other.write_text("other install", encoding="utf-8")
        has_ui = len(names) > 1
        release("v1.2.3-1", PASEO % "one", UI)
        done = run("install")
        assert done.returncode == 0 and json.loads(done.stdout)["changed"], done
        assert f"left {other}, not a turbopaseo link" in done.stderr, done
        assert str(other) not in run("doctor").stdout
        assert installed() == ("one", has_ui)
        assert other.read_text(encoding="utf-8") == "other install"
        commands = ["paseo-tp", "tpui"][: len(names)]
        assert sorted(os.listdir(links)) == ["paseo", *commands], "a draft stays"
        for command in commands:
            assert os.readlink(links / command) == str(opt / "current" / command)
        assert json.loads(run("install").stdout)["changed"] is False

        latest = "v1.2.3-2"
        release(latest, OLD_PASEO % "two", "#!/bin/sh\nexit 127\n")
        done = run("install")
        assert done.returncode == 0 and ("left out tpui" in done.stderr) == has_ui, done
        assert installed() == ("two", False)
        assert other.read_text(encoding="utf-8") == "other install"
        other.unlink()
        (links / "paseo-tp").rename(other)
        assert json.loads(run("install").stdout)["changed"] is True
        assert installed() == ("two", False)
        assert os.readlink(other) == os.readlink(links / "paseo-tp") == str(opt / "current/paseo")
        assert str(other) not in run("doctor").stdout
        other.unlink()
        assert str(other) in run("doctor").stdout
        assert run("rollback").returncode == 0
        assert os.readlink(other) == os.readlink(links / "paseo-tp") == str(opt / "current/paseo-tp")
        assert os.readlink(opt / "current/paseo") == "paseo-tp"
        assert run("rollback").returncode == 0 and installed() == ("two", False)
        other.unlink()
        other.symlink_to("/another/installation/paseo")

        latest = "v1.2.3-3"
        release(latest, PASEO % "three", UI)
        files[f"/download/{latest}/{names[-1]}"] += b"#"
        done = run("install")
        assert done.returncode != 0 and "checksum mismatch" in done.stderr, done
        release(latest, "#!/bin/sh\nexit 1\n", UI)
        done = run("install")
        assert done.returncode != 0 and "could not unpack itself" in done.stderr, done
        assert installed() == ("two", False)

        local = Path(root) / names[0]
        local.write_text(PASEO % "local", encoding="utf-8")
        assert "does not exist" in run("install", str(local)).stderr
        digest = hashlib.sha256(local.read_bytes()).hexdigest()
        Path(f"{local}.sha256").write_text(f"{digest}  {names[0]}\n", encoding="utf-8")
        assert run("install", str(local)).returncode == 0
        assert installed() == ("local", False)

        kept = [f"paseo-1.2.3-porffor-{host}{revision}" for revision in ("", "-2", "-3")]
        assert os.readlink(opt / "current") == kept[2]
        assert (opt / "previous").read_text() == f"{kept[1]}\n"
        assert run("rollback").returncode == 0
        assert os.readlink(opt / "current") == kept[1] and installed() == ("two", False)
        assert sorted(os.listdir(links)) == ["paseo", "paseo-tp"], "a draft stays"
        assert sorted(os.listdir(opt)) == ["current", *kept, "previous", "release"]
        assert run("remove").returncode == 0
        assert os.readlink(other) == "/another/installation/paseo"
        assert not (links / "paseo-tp").is_symlink()

        other.unlink()
        assert run("install", str(local)).returncode == 0
        assert os.readlink(other) == os.readlink(links / "paseo-tp") == str(opt / "current/paseo-tp")
        assert run("remove").returncode == 0 and os.listdir(links) == []
        (links / "paseo-tp").write_text("other", encoding="utf-8")
        done = run("install", str(local))
        assert done.returncode == 4 and os.listdir(links) == ["paseo-tp"], done
        assert (links / "paseo-tp").read_text(encoding="utf-8") == "other"

        # Exercise `tp update --check`, `--only tpui`, and Linux `--appimage`.
        (links / "paseo-tp").unlink()
        latest = "v1.2.3-4"
        release(latest, PASEO % "four", UI)
        if has_ui:
            appimage_name = "tpui-linux-x64.AppImage"
            appimage_body = (UI + "# appimage-v4\n").encode()
            appimage_sum = hashlib.sha256(appimage_body).hexdigest()
            files[f"/download/{latest}/{appimage_name}"] = appimage_body
            files[f"/download/{latest}/{appimage_name}.sha256"] = f"{appimage_sum}  {appimage_name}\n".encode()
        chk = json.loads(run("update", "--check").stdout)
        assert chk["tag"] == latest and chk["paseo_update_available"] is True and chk["update_available"] is True, chk
        done = run("install")
        assert done.returncode == 0 and installed() == ("four", has_ui), done
        chk_done = json.loads(run("update", "--check", "--only", "paseo-tp").stdout)
        assert chk_done["paseo_update_available"] is False and chk_done["update_available"] is False, chk_done
        if has_ui:
            up_img = run("update", "--only", "tpui", "--appimage")
            assert up_img.returncode == 0 and json.loads(up_img.stdout)["tpui_changed"] is True, up_img
            assert os.readlink(links / "tpui") == str(opt / "current" / "tpui.AppImage")
            chk_img = json.loads(run("update", "--check", "--only", "tpui", "--appimage").stdout)
            assert chk_img["tpui_update_available"] is False, chk_img
            # Updating again is a no-op when SHA-256 matches.
            up_again = run("update", "--only", "tpui")
            assert up_again.returncode == 0 and json.loads(up_again.stdout)["tpui_changed"] is False, up_again
        assert run("remove").returncode == 0
    server.shutdown()


def check_transcribe(folder: Path, run) -> None:
    """A release's transcribe.json makes tp fetch that library, only with its checksum, and do without it."""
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

        def release(name: str, sha256: str) -> str:
            """A paseo-tp stand-in whose files hold a manifest."""
            manifest = json.dumps({"version": "1", "url": url, "sha256": sha256})
            program = folder / name
            program.write_text(f"{PASEO % name}printf '%s' '{manifest}' > transcribe.json\n", encoding="utf-8")
            line = f"{hashlib.sha256(program.read_bytes()).hexdigest()}  {name}\n"
            Path(f"{program}.sha256").write_text(line, encoding="utf-8")
            return str(program)

        current = folder.parent / "opt" / "turbopaseo" / "current"
        installed = current / "transcribe"
        done = run("install", release("bad-library", "0" * 64))
        assert done.returncode == 0 and "checksum mismatch for transcribe.cpp" in done.stderr, done
        assert current.exists() and not installed.exists()
        assert sorted(path.name for path in current.resolve().glob("transcribe*")) == ["transcribe.json"]
        done = run("install", release("good-library", digest))
        assert done.returncode == 0, done
        assert (installed / "libtranscribe.so").read_text(encoding="utf-8") == "library"
        assert run("remove").returncode == 0
        server.shutdown()


def check_bundled_plugins(folder: Path, paseo_home: Path, tp: str, base_env: dict[str, str]) -> None:
    """Checks bundled plugin seeding, update refresh, user preservation and deletion respect in native tp."""
    folder.mkdir(parents=True, exist_ok=True)
    env = {**base_env, "PASEO_HOME": str(paseo_home)}

    def run(*args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [tp, *args],
            check=False,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=60,
        )

    def make_release(name: str, ver: str) -> str:
        program = folder / name
        program.write_text(
            f"{PASEO % name}"
            "mkdir -p plugins/sortie plugins/paseo-alias plugins/user-owned\n"
            'printf \'{"id":"sortie"}\' > plugins/sortie/paseo-plugin.json\n'
            f"printf 'sortie-{ver}\\n' > plugins/sortie/index.server.ts\n"
            'printf \'{"id":"paseo-alias"}\' > plugins/paseo-alias/paseo-plugin.json\n'
            f"printf 'alias-{ver}\\n' > plugins/paseo-alias/index.server.ts\n"
            'printf \'{"id":"user-owned"}\' > plugins/user-owned/paseo-plugin.json\n'
            f"printf 'bundled-user-{ver}\\n' > plugins/user-owned/index.server.ts\n",
            encoding="utf-8",
        )
        line = f"{hashlib.sha256(program.read_bytes()).hexdigest()}  {name}\n"
        Path(f"{program}.sha256").write_text(line, encoding="utf-8")
        return str(program)

    plugins_dir = paseo_home / "plugins"
    user_dir = plugins_dir / "user-owned"
    user_dir.mkdir(parents=True, exist_ok=True)
    (user_dir / "index.server.ts").write_text("custom-user\n", encoding="utf-8")

    done = run("install", make_release("plugins-v1", "v1"))
    assert done.returncode == 0, done
    assert (plugins_dir / "sortie" / "index.server.ts").read_text(encoding="utf-8") == "sortie-v1\n"
    assert (plugins_dir / "sortie" / ".turbopaseo-bundled").is_file()
    assert (plugins_dir / "paseo-alias" / "index.server.ts").read_text(encoding="utf-8") == "alias-v1\n"
    assert (user_dir / "index.server.ts").read_text(encoding="utf-8") == "custom-user\n"
    assert not (user_dir / ".turbopaseo-bundled").exists()
    state = json.loads((plugins_dir / ".turbopaseo-seeded.json").read_text(encoding="utf-8"))
    assert state["seeded"] == ["paseo-alias", "sortie"], state
    assert (os.stat(plugins_dir / ".turbopaseo-seeded.json").st_mode & 0o777) == 0o600
    cfg = json.loads((paseo_home / "config.json").read_text(encoding="utf-8"))
    assert cfg["pluginsEnabled"] is True
    assert set(cfg["plugins"]) == {"paseo-alias", "sortie"}, cfg

    # User deletes paseo-alias; next release must update sortie and NOT re-seed paseo-alias.
    for child in (plugins_dir / "paseo-alias").iterdir():
        child.unlink()
    (plugins_dir / "paseo-alias").rmdir()

    done2 = run("install", make_release("plugins-v2", "v2"))
    assert done2.returncode == 0, done2
    assert (plugins_dir / "sortie" / "index.server.ts").read_text(encoding="utf-8") == "sortie-v2\n"
    assert not (plugins_dir / "paseo-alias").exists()
    assert (user_dir / "index.server.ts").read_text(encoding="utf-8") == "custom-user\n"

    # Explicit `tp plugins sync` is idempotent.
    sync_out = run("plugins", "sync", "--home", str(paseo_home))
    assert sync_out.returncode == 0, sync_out
    sync_data = json.loads(sync_out.stdout)
    assert sync_data["changed"] is False, sync_data
    assert sync_data["unchanged"] == ["sortie"], sync_data
    assert sync_data["skipped_user"] == ["user-owned"], sync_data
    assert sync_data["skipped_removed"] == ["paseo-alias"], sync_data
    assert run("remove").returncode == 0


def main() -> None:
    tp = str(Path(sys.argv[1]).resolve())
    if not tp.endswith(".exe"):
        check_install(tp)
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
        links = Path(root) / "bin"
        links.mkdir()
        cli = links / ("paseo-tp.cmd" if os.name == "nt" else "paseo-tp")
        original = links / ("paseo.cmd" if os.name == "nt" else "paseo")
        for path in (cli, original):
            path.write_text("other install", encoding="utf-8")
        release = Path(root) / "opt/turbopaseo/old"
        release.mkdir(parents=True)
        (release / ".tp-tag").write_text("legacy", encoding="utf-8")
        (release / ("paseo.exe" if os.name == "nt" else "paseo")).touch()
        fails("conflict", "rollback", "legacy")
        assert cli.read_text(encoding="utf-8") == "other install"
        cli.unlink()
        assert data("rollback", "legacy")["changed"]
        if os.name == "nt":
            assert str(release / "paseo.exe") in cli.read_text(encoding="utf-8")
        else:
            # The temporary folder of macOS is behind a link.
            assert cli.resolve() == (release / "paseo").resolve()
        assert data("remove")["changed"]
        assert original.read_text(encoding="utf-8") == "other install"
        assert not cli.exists() and not cli.is_symlink()
        fails("usage", "status", "--follow")
        fails("usage", "status", "--fix")
        fails("usage", "logs", "--lines=abc")

        # Exercise tp migrate in non-interactive JSON mode (dry-run, fix, idempotency).
        mig_release = Path(root) / "opt/turbopaseo/paseo-0.23.0-porffor-test"
        mig_release.mkdir(parents=True)
        (mig_release / ".tp-tag").write_text("v0.23.0-test\n", encoding="utf-8")
        mig_bin = mig_release / ("paseo-tp.exe" if os.name == "nt" else "paseo-tp")
        mig_bin.write_text("#!/bin/sh\necho ok\n", encoding="utf-8")
        if os.name == "nt":
            (Path(root) / "opt/turbopaseo/current").write_text(f"{mig_release.name}\n", encoding="utf-8")
        else:
            os.symlink(mig_release.name, Path(root) / "opt/turbopaseo/current")
            os.symlink(str(Path(root) / "opt/turbopaseo/current/paseo-tp"), cli)
        # original (bin/paseo) currently holds "other install"
        dry_mig = data("migrate", "--dry-run", "--apply")
        assert dry_mig["dry_run"] is True and dry_mig["changed"] is False
        assert dry_mig["applied"] == []
        assert any(f["id"] == "links.foreign_paseo" for f in dry_mig["findings"]), dry_mig
        assert original.read_text(encoding="utf-8") == "other install"
        if os.name == "posix":
            # Only Linux has systemd.
            unit_file = Path(root) / "systemd/user/paseo.service"
            unit_backup = unit_file.with_name("paseo.service.pre-tp-migrate.bak")
            if sys.platform == "linux":
                unit_file.parent.mkdir(parents=True, exist_ok=True)
                unit_file.write_text(
                    "[Service]\nExecStart=/usr/bin/paseo daemon run --home %h/.paseo\n",
                    encoding="utf-8",
                )
            fix_mig = data("migrate", "--fix")
            assert fix_mig["changed"] is True
            assert (links / "paseo.pre-tp-migrate.bak").read_text(encoding="utf-8") == "other install"
            assert original.resolve() == mig_bin.resolve()
            if sys.platform == "linux":
                assert unit_backup.exists()
                assert "paseo-tp daemon run" in unit_file.read_text(encoding="utf-8")
            again_mig = data("migrate", "--fix")
            assert again_mig["changed"] is False and again_mig["applied"] == []
            unit_file.unlink(missing_ok=True)
            unit_backup.unlink(missing_ok=True)
            (links / "paseo.pre-tp-migrate.bak").unlink()
        assert data("remove")["changed"]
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
        for name in ("cache-mount", "var-tmp-mount", "scratch-mount", "npm-mount"):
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
        assert (
            fails("usage", "config", "workspace-sandbox", "auto")["hint"]
            == "did you mean: tp config set workspace-sandbox auto"
        )
        for name in (
            "workspace-sandbox",
            "workspace-memory",
            "workspace-swap",
            "workspace-cpu",
            "workspace-tasks",
        ):
            assert data("config", "get", name)["value"] == "none"
        fails("usage", "config", "set", "workspace-sandbox", "bogus")
        fails("usage", "config", "set", "workspace-memory", "4M")
        fails("usage", "config", "set", "workspace-memory", "101%")
        fails("usage", "config", "set", "workspace-swap", "-1G")
        fails("usage", "config", "set", "workspace-cpu", "0%")
        fails("usage", "config", "set", "workspace-cpu", "0.05")
        fails("usage", "config", "set", "workspace-tasks", "8")
        fails("usage", "config", "set", "workspace-tasks", "abc")
        (home / "config.json").write_text(
            json.dumps(
                {
                    "daemon": {
                        "workspaceSandbox": {
                            "mode": "cgroup",
                            "memory": "2G",
                            "swap": "0",
                            "cpu": "50%",
                            "tasks": 256,
                        }
                    }
                }
            ),
            encoding="utf-8",
        )
        assert data("config", "get", "workspace-sandbox")["value"] == "cgroup"
        assert data("config", "get", "workspace-memory")["value"] == "2G"
        assert data("config", "get", "workspace-swap")["value"] == "0"
        assert data("config", "get", "workspace-cpu")["value"] == "50%"
        assert data("config", "get", "workspace-tasks")["value"] == "256"
        cfg_names = {item["name"] for item in data("config")["items"]}
        assert {
            "workspace-sandbox",
            "workspace-memory",
            "workspace-swap",
            "workspace-cpu",
            "workspace-tasks",
        } <= cfg_names
        (Path(root) / "turbopaseo" / "config.json").write_text("{")
        fails("parse", "config")
        assert os.listdir(Path(root) / "turbopaseo") == ["config.json"], "a draft stays"
        (Path(root) / "turbopaseo" / "config.json").write_text("{")
        fails("parse", "config")

        if os.name == "posix":
            check_transcribe(Path(root) / "transcribe", run)
            check_bundled_plugins(Path(root) / "bundled-plugins", Path(root) / "plugins-home", tp, env)
    print("tp-check: passed")


main()
