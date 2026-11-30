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
    def do_POST(self):
        assert self.path == "/api/chat"
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        trail = [m["content"] for m in request["messages"] if m["role"] == "user"]
        response = {"message": {"role": "assistant", "content": " | ".join(trail)}}
        if trail[-1] == "exercise tool rounds":
            results = [m for m in request["messages"] if m["role"] == "tool"]
            assert request["tools"][0]["function"]["name"] == "workspace_command"
            if len(results) < 6:
                count = 1 if results else 5
                response["message"]["tool_calls"] = [
                    {"function": {"name": "workspace_command", "arguments": {"command": "pwd"}}}
                    for _ in range(count)
                ]
            else:
                assert len(results) == 6 and all(result["content"] for result in results)
                response["message"]["content"] = "received all six tool results"
        if trail[-1] == "verify configured agent":
            response["message"]["content"] = json.dumps([request["model"], request["messages"][0]["content"]])
        if trail[-1] == "verify recalled notes":
            response["message"]["content"] = json.dumps(trail)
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

        def start():
            runtime = subprocess.Popen([binary, "serve"], env=env, stdout=subprocess.PIPE, text=True)
            line = runtime.stdout.readline()
            assert line.startswith("Octopus listening at http://"), line
            return runtime, line.split()[-1]

        runtime, origin = start()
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

            def settled(task, expected="completed"):
                deadline = time.monotonic() + 90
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

            tool_agent = request("/api/v1/agents", {
                "name": "Tool rounds", "model": "fixture", "workspace_commands": True, "instructions": "",
            })
            tool_task = dict(task, id=str(uuid4()), agent_id=tool_agent["id"], text="exercise tool rounds")
            request("/api/v1/tasks", tool_task)
            tool_messages = settled(tool_task["id"])
            assert sum(m["role"] == "tool" for m in tool_messages) == 6
            assert tool_messages[-1]["text"] == "received all six tool results"

            if sandbox:
                command = dict(task, id=str(uuid4()), action="command",
                               text="set -eu; test $(id -u) -ne 0; . /etc/os-release; test \"$ID\" = debian; "
                                    "test ! -w /etc; test ! -e /run/podman/podman.sock; printf isolated > proof; cat proof")
                assert request("/api/v1/tasks", command)["status"] == "queued"
                assert settled(command["id"])[-1]["text"].strip() == "isolated"
                assert (Path(data) / "workspaces" / project["id"] / "proof").read_text() == "isolated"

            runtime.terminate()
            assert runtime.wait(timeout=20) == 0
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
            memory = "/api/v1/agents/octopus/memory"
            initial = request(memory)
            request("/api/v1/tasks/home/messages", {"id": str(uuid4()), "text": "记住：默认使用中文。"})
            assert "MEMORY.md" in settled("home")[-1]["text"]
            saved_note = request(memory)
            assert "默认使用中文。" in saved_note["text"]
            request(memory, dict(initial, text="stale draft"), status=409)
            request(memory, dict(saved_note, text="a" * 16385), status=409)
            request(memory, dict(saved_note, text="默认使用中文。\n- 用公制单位"))
            assert (Path(data) / "memories/octopus/MEMORY.md").read_text() == "默认使用中文。\n- 用公制单位"
            for agent_id in ("octopus", agent["id"]):
                updated = request("/api/v1/agents/" + agent_id, {
                    "name": "Edited agent", "model": "custom-model", "provider": "ollama",
                    "instructions": "Keep a journal.", "workspace_commands": False,
                })
                assert updated["id"] == agent_id and updated["instructions"] == "Keep a journal."
            runtime.terminate()
            assert runtime.wait(timeout=20) == 0
            runtime, origin = start()
            saved = {item["id"]:item for item in request("/api/v1/overview")["agents"]}
            assert saved["octopus"]["model"] == "custom-model" and saved[agent["id"]]["name"] == "Edited agent"
            for task_id in ("home", task["id"]):
                request(f"/api/v1/tasks/{task_id}/messages", {"id":str(uuid4()),"text":"verify configured agent"})
                model_id, instructions = json.loads(settled(task_id)[-1]["text"])
                assert model_id == "custom-model" and "Keep a journal." in instructions
            for agent_id in ("octopus", agent["id"]):
                fresh = dict(task, id=str(uuid4()), agent_id=agent_id, text="verify recalled notes")
                request("/api/v1/tasks", fresh)
                recalled = json.loads(settled(fresh["id"])[-1]["text"])
                assert any("用公制单位" in entry for entry in recalled) == (agent_id == "octopus")
            request(memory, dict(request(memory), text=""))
            assert request(memory)["text"] == ""
            print("Verified explicit memory capture, file edits, conflicts, clearing and isolated cross-task recall after restart.")
            print("Verified edits survive restart and both Home and existing tasks use the updated model and instructions.")
            print("Verified task lifecycle, Ollama, legacy data migration, and per-Agent provider selection.")
            if sandbox:
                print("Verified Debian Slim execution and Project workspace isolation with rootless Podman and crun.")
        finally:
            runtime.terminate()
            runtime.wait(timeout=20)
            model.shutdown()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=lambda path: str(Path(path).resolve()))
    parser.add_argument("--sandbox", action="store_true")
    args = parser.parse_args()
    check(args.binary, args.sandbox)
