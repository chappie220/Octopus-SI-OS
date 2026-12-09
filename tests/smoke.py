#!/usr/bin/env python3
import argparse
import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import secrets
import sqlite3
import subprocess
import tempfile
import threading
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4


class ModelFixture(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path not in ("/host-check", "http://octopus-proxy.invalid/host-check"):
            self.send_error(404)
            return
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"Reached host loopback")

    def do_POST(self):
        assert self.path == "/api/chat"
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        trail = [m["content"] for m in request["messages"] if m["role"] == "user"]
        response = {"message": {"role": "assistant", "content": " | ".join(trail)}}
        body = json.dumps(response).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def check(binary, sandbox):
    with tempfile.TemporaryDirectory() as data, ThreadingHTTPServer(("127.0.0.1", 0), ModelFixture) as model:
        threading.Thread(target=model.serve_forever, daemon=True).start()
        legacy_agent = str(uuid4())
        with sqlite3.connect(Path(data) / "octopus.sqlite3") as db:
            db.execute("""CREATE TABLE agents (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, model TEXT NOT NULL,
                instructions TEXT NOT NULL, commands INTEGER NOT NULL CHECK(commands IN (0, 1))
            )""")
            db.execute("INSERT INTO agents VALUES (?, 'Legacy', 'fixture', '', 0)", (legacy_agent,))
        db.close()
        token = secrets.token_hex(32)
        env = dict(os.environ, OCTOPUS_DATA=data, OCTOPUS_PORT="0", OCTOPUS_TOKEN=token,
                   OCTOPUS_MODEL="fixture", OCTOPUS_OLLAMA_URL=f"http://127.0.0.1:{model.server_port}")
        env.pop("OCTOPUS_PROVIDER", None)
        env.pop("OCTOPUS_OPENROUTER_API_KEY", None)
        env.pop("OCTOPUS_SANDBOX_PROXY", None)

        def start():
            runtime = subprocess.Popen([binary, "serve"], env=env, stdout=subprocess.PIPE, text=True)
            line = runtime.stdout.readline()
            assert line.startswith("Octopus listening at http://"), line
            return runtime, line.split()[-1]

        def workspace_control(action):
            return subprocess.check_output([binary, "sandbox", action], env=env, text=True, timeout=45)

        def site_ready(address):
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                try:
                    with urlopen(address, timeout=2) as response:
                        assert response.read() == b"Persistent site"
                        return
                except OSError:
                    time.sleep(0.2)
            raise AssertionError(f"Sandbox site did not respond at {address}")

        runtime, origin = start()
        container = None
        try:
            def request(path, body=None, *, auth=True, status=200):
                headers = {"Authorization": f"Bearer {token}"} if auth else {}
                if body is not None:
                    headers["Content-Type"] = "application/json"
                request = Request(origin + path, headers=headers,
                                  data=json.dumps(body).encode() if body is not None else None)
                try:
                    response = urlopen(request, timeout=4)
                except HTTPError as error:
                    assert error.code == status, (path, error.code, error.read())
                    return
                with response:
                    assert response.status == status, path
                    return json.load(response)

            def settled(task, expected="completed", timeout=90):
                deadline = time.monotonic() + timeout
                while time.monotonic() < deadline:
                    item = request(f"/api/v1/tasks/{task}")
                    if item["task"]["status"] in ("completed", "failed"):
                        assert item["task"]["status"] == expected, item
                        return item["messages"]
                    time.sleep(0.1)
                raise AssertionError("Task did not settle")

            request("/", auth=False, status=404)
            request("/api/v1/overview", auth=False, status=401)
            overview = request("/api/v1/overview")
            assert overview["provider"] == "Ollama"
            assert overview["providers"] == ["ollama"]
            assert next(a for a in overview["agents"] if a["id"] == legacy_agent)["provider"] == "ollama"
            project = request("/api/v1/projects", {"name": "Development"})
            agent = request("/api/v1/agents", {
                "name": "Reviewer", "model": "fixture", "instructions": "", "workspace_commands": sandbox,
            })
            task = {
                "id": str(uuid4()), "title": "First Task", "project_id": project["id"],
                "agent_id": agent["id"], "text": "first", "action": "chat",
            }
            assert request("/api/v1/tasks", task)["id"] == task["id"]
            assert request("/api/v1/tasks", task)["id"] == task["id"]
            assert [message["text"] for message in settled(task["id"])] == ["first", "first"]
            followup = {"id": str(uuid4()), "text": "second"}
            request(f"/api/v1/tasks/{task['id']}/messages", followup)
            request(f"/api/v1/tasks/{task['id']}/messages", followup)
            assert [message["text"] for message in settled(task["id"])] == [
                "first", "first", "second", "first | second",
            ]

            if sandbox:
                status = workspace_control("status")
                container = next(line.split()[1] for line in status.splitlines() if line.startswith("Container: "))
                assert "State: not created" in status
                workspace = Path(data) / "workspaces"
                (workspace / "host-proof").write_text("from-host")

                def command(text, *, project_id=project["id"], timeout=90):
                    job = dict(task, id=str(uuid4()), project_id=project_id, action="command", text=text)
                    assert request("/api/v1/tasks", job)["status"] == "queued"
                    return settled(job["id"], timeout=timeout)[-1]["text"].strip()

                assert command('set -e; test "$SHELL" = /bin/bash; words=(default bash); printf "%s" "${words[1]}"') == "bash"
                command("set -eu; test $(id -u) -eq 0; . /etc/os-release; test \"$ID\" = debian; "
                        "test ! -e /run/podman/podman.sock; test \"$(pwd)\" = /workspace; "
                        "test \"$(cat host-proof)\" = from-host; printf shared > proof; "
                        "apt-get -qq update; apt-get -qq install -y busybox; "
                        "mkdir -p .octopus site; printf 'Persistent site' > site/index.html; "
                        "printf 'exec busybox httpd -f -p 0.0.0.0:8080 -h /workspace/site\\n' "
                        "> .octopus/start-sites.sh", timeout=300)
                assert (workspace / "proof").read_text() == "shared"
                assert (workspace / "proof").stat().st_uid == os.getuid()
                second_project = request("/api/v1/projects", {"name": "Shared"})
                assert command("set -eu; command -v busybox >/dev/null; cat proof",
                               project_id=second_project["id"]) == "shared"
                assert "State: stopped" in workspace_control("stop")
                status = workspace_control("start")
                address = next(line.split()[1] for line in status.splitlines() if line.startswith("Site: "))
                site_ready(address)
                assert command("readlink /proc/self/ns/net") != os.readlink("/proc/self/ns/net")
                assert command(f"busybox wget -Y off -qO- http://host.containers.internal:{model.server_port}/host-check") == "Reached host loopback"

            runtime.terminate()
            assert runtime.wait(timeout=20) == 0
            if sandbox:
                site_ready(address)
                env["OCTOPUS_SANDBOX_PROXY"] = f"http://127.0.0.1:{model.server_port}"
            env.update(OCTOPUS_PROVIDER="openrouter", OCTOPUS_OPENROUTER_API_KEY="fixture-key")
            runtime, origin = start()
            assert request("/api/v1/tasks/" + task["id"])["task"]["status"] == "completed"
            overview = request("/api/v1/overview")
            assert overview["provider"] == "OpenRouter"
            assert overview["providers"] == ["ollama", "openrouter"]
            agents = {a["id"]: a for a in overview["agents"]}
            assert agents["octopus"]["provider"] == "openrouter"
            assert agents[agent["id"]]["provider"] == "ollama"
            assert agents[legacy_agent]["provider"] == "ollama"
            router_agent = request("/api/v1/agents", {
                "name": "Router", "model": "fixture/model", "provider": "openrouter",
                "instructions": "", "workspace_commands": False,
            })
            assert router_agent["provider"] == "openrouter"
            request(f"/api/v1/tasks/{task['id']}/messages", {"id": str(uuid4()), "text": "third"})
            assert settled(task["id"])[-1]["text"] == "first | second | third"
            print("Verified task lifecycle, Ollama, legacy data migration, and per-Agent provider selection.")
            if sandbox:
                assert command("set -eu; command -v busybox >/dev/null; cat proof") == "shared"
                assert command("busybox wget -qO- http://octopus-proxy.invalid/host-check") == "Reached host loopback"
                command("set -eu; apt-get -qq purge -y busybox; ! command -v busybox")
                print("Verified global Podman workspace, host storage, APT install/purge, persistent site, and host loopback proxy.")
        finally:
            runtime.terminate()
            runtime.wait(timeout=20)
            model.shutdown()
            if container:
                subprocess.run(["podman", "--remote=false", "--runtime=crun", "rm", "-f", "--ignore", container],
                               check=True, timeout=30)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=lambda path: str(Path(path).resolve()))
    parser.add_argument("--sandbox", action="store_true")
    args = parser.parse_args()
    check(args.binary, args.sandbox)
