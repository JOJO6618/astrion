#!/usr/bin/env python3
"""Two real Hosts: remote knowledge tools must read Host B, never Host A.

This is the knowledge-tool counterpart to ``remote_workspace_connect_e2e.py``.
Two production Host processes are paired on an isolated loopback Relay.  Host A
starts a conversation, lists Host B's opened workspace, connects to it, and a
local OpenAI-compatible SSE model asks the four read-only knowledge tools:

``search_skills`` -> ``read_skill`` ->
``search_project_memory`` -> ``recall_project_memory``

Both workspaces intentionally contain a same-named skill and a same-named
project-memory topic.  Host A's copies carry A-only markers; Host B's copies
carry B-only markers.  Every tool result must contain the B marker and must not
contain the A marker, proving that the connected conversation executes
knowledge tools against the target workspace instead of falling back to the
controller's local copy.

Everything runs under one temporary directory with loopback-only sockets.  It
never uses a real account, real model provider, production Relay, or any path
outside the fixture root.  The test only writes temporary fixtures and evidence;
it does not change product code or Git configuration.
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import secrets
import shutil
import signal
import sys
import tempfile
import threading
import time
import traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "test/2026-12-06_RemoteWindowsVerification"))
import windows_browser_probe  # noqa: E402
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_connect_e2e as connect  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402
import runner_host_shared_write_e2e as approval_fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "remote-knowledge-e2e-owner"
PASSWORD = "remote-knowledge-e2e-" + secrets.token_urlsafe(18)
HOST_A_NAME = "remote-knowledge-host-a"
HOST_B_NAME = "remote-knowledge-host-b"
LABEL_A = "Remote Knowledge Host A"
LABEL_B = "Remote Knowledge Host B"
PROBE = "REMOTE_KNOWLEDGE_TARGET_PROBE"
SKILL_ID = "shared-remote-skill"
MEMORY_NAME = "shared-remote-topic"
SEARCH_SKILL_KEYWORD = "shared-knowledge-keyword"
SEARCH_MEMORY_KEYWORD = "shared-memory-keyword"
A_SKILL_MARKER = "HOST_A_SKILL_MARKER_4D2A"
B_SKILL_MARKER = "HOST_B_SKILL_MARKER_8F71"
A_MEMORY_MARKER = "HOST_A_MEMORY_MARKER_6C39"
B_MEMORY_MARKER = "HOST_B_MEMORY_MARKER_A5E2"
CALL_LIST = "knowledge_list"
CALL_CONNECT = "knowledge_connect"
CALL_SEARCH_SKILLS = "knowledge_search_skills"
CALL_READ_SKILL = "knowledge_read_skill"
CALL_SEARCH_MEMORY = "knowledge_search_memory"
CALL_RECALL_MEMORY = "knowledge_recall_memory"
ARCHIVE_PROBE = "REMOTE_ARCHIVE_AND_SAVE_PROBE"
ARCHIVE_ID = "remote-library-fixture"
ARCHIVE_SOURCE = f"drafts/{ARCHIVE_ID}"
CALL_ARCHIVE = "knowledge_archive_skill"
CALL_ARCHIVE_READ = "knowledge_read_archived_skill"
CALL_SAVE = "knowledge_save_webpage"
CALL_VLM = "knowledge_analyze_remote_image"
BROWSER_PROBE = "REMOTE_BROWSER_TARGET_PROBE"
BROWSER_FILE_PROBE = "BROWSER_FILE_PROBE"
WORKFLOW_PROBE = "REMOTE_WORKFLOW_PROBE"
WORKFLOW_NAME = "remote-workflow-fixture"
WORKFLOW_CALLS = (
    ("activate_workflow", {"name": WORKFLOW_NAME}),
    ("report_workflow_stage", {"summary": "Fixture stage completed"}),
    ("choose_workflow_branch", {"target_node_id": "next"}),
    ("deactivate_workflow", {"reason": "Fixture completed"}),
)
CALL_BROWSER_NAVIGATE = "remote_browser_navigate"
CALL_BROWSER_REJECT = "remote_browser_click_rejected"
CALL_BROWSER_CLICK = "remote_browser_click_approved"
CALL_BROWSER_SHOT = "remote_browser_screenshot"
CALL_BROWSER_TABS = "remote_browser_tabs"
PAGE_TEXT = "Fixture page to be saved into Host B."
VLM_RESULT = "The fixture received Host B's exact image."
IMAGE_B = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jQ2sAAAAASUVORK5CYII=")


def wait_for(label: str, read, *, timeout: float = 40.0):
    return base.wait_for(label, read, timeout=timeout, interval=0.2)


def answer_chunk(handler: BaseHTTPRequestHandler, delta: dict, finish: str | None = None) -> None:
    event = {"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
    handler.wfile.write(("data: " + json.dumps(event, ensure_ascii=False) + "\n\n").encode())
    handler.wfile.flush()


class KnowledgeModel(BaseHTTPRequestHandler):
    """A deterministic fake model; it never talks to a real provider."""

    def do_GET(self) -> None:
        if self.path == "/fixture-page":
            payload = PAGE_TEXT.encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return
        if not self.path.rstrip("/").endswith("/models"):
            self.send_error(404)
            return
        payload = json.dumps(
            {
                "data": [
                    {
                        "id": fixture.MODEL_KEY,
                        "name": fixture.MODEL_KEY,
                        "max_output_tokens": 4096,
                    }
                ]
            }
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_POST(self) -> None:
        try:
            length = int(self.headers.get("Content-Length") or "0")
            body = json.loads(self.rfile.read(length)) if length else {}
            if body.get("model") == "fixture-ocr":
                actual = body["messages"][0]["content"][0]["image_url"]["url"]
                assert actual == "data:image/png;base64," + base64.b64encode(IMAGE_B).decode()
                payload = json.dumps({"choices": [{"message": {"content": VLM_RESULT}}]}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)
                return
            tools = [tool["function"]["name"] for tool in body.get("tools", [])]
            messages = body.get("messages", [])
            user = next(
                (
                    message.get("content")
                    for message in reversed(messages)
                    if message.get("role") == "user"
                    and isinstance(message.get("content"), str)
                    and not message["content"].startswith("【浏览器】")
                ),
                "",
            )
            results = {}
            for message in messages:
                if message.get("role") != "tool":
                    continue
                call_id = message.get("tool_call_id")
                if isinstance(call_id, str):
                    results[call_id] = connect.result_of([message], call_id)
            with self.server.lock:
                self.server.requests.append(
                    {"user": user, "tools": tools, "results": results}
                )
            self._user = user
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            self.respond(user, results)
        except (BrokenPipeError, ConnectionResetError):
            pass
        except Exception as error:
            self.server.errors.append(repr(error))
            try:
                self.send_error(500, "remote knowledge fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if user == windows_browser_probe.PROBE:
            windows_browser_probe.respond(self, results)
        elif user in {"BROWSER_PAUSE", "BROWSER_DESTROY", "BROWSER_DESTROY_OFFLINE"}:
            if user in results: self.answer("returned to controller")
            else: self.tool_call(fixture.CONNECT, {"target":"@disconnect", "intent":"返回本机", "destroy_previous":user != "BROWSER_PAUSE"}, user)
        elif user in {"BROWSER_CONNECT_OTHER", "BROWSER_RESUME", "BROWSER_CONNECT_FRESH"}:
            listed = f"{user}_list"
            if user in results: self.answer("connection result received")
            elif listed in results: self.tool_call(fixture.CONNECT, {"target":connect.first_target(results[listed]),"intent":"连接目标"}, user)
            else: self.tool_call(fixture.LIST, {"intent":"列出目标"}, listed)
        elif user in {"BROWSER_OTHER_TABS", "BROWSER_RESUMED_TABS", "BROWSER_FRESH_TABS"}:
            if user in results: self.answer("tab state received")
            else: self.tool_call("browser_tabs", {"action":"list","intent":"核对目标标签"}, user)
        elif user == WORKFLOW_PROBE:
            for tool, args in WORKFLOW_CALLS:
                call_id = f"remote_{tool}"
                if call_id not in results:
                    self.tool_call(tool, args, call_id)
                    return
            self.answer("workflow transitions observed")
        elif user == "REMOTE_CHILDREN_CREATE":
            for name in ("child-a", "child-b"):
                if name not in results:
                    self.tool_call("create_sub_agent", {"name":name,"summary":"Isolated target test", "task":f"REMOTE_CHILD_FIXTURE {name}",
                        "intelligence":"low","access_level":"working_dir_write","working_dir":name,"worktree":None}, name)
                    return
            self.answer("two target actors started")
        elif "REMOTE_CHILD_FIXTURE child-" in user:
            name = re.search(r"REMOTE_CHILD_FIXTURE (child-[ab])", user).group(1)
            assert self.server.children_continue.wait(150), "parent did not pause the fixture"
            if f"{name}_root_read" not in results:
                self.tool_call("read_file", {"path": "/workspace/child-root.txt", "type": "read"}, f"{name}_root_read")
            elif f"{name}_write" not in results:
                self.tool_call("write_file", {"file_path":"child.txt","content":name}, f"{name}_write")
            elif f"{name}_cwd" not in results:
                self.tool_call("run_command", {"command":"pwd","timeout":12}, f"{name}_cwd")
            else:
                self.answer("target child completed")
        elif user == "REMOTE_PROCESS_PROBE":
            calls = (
                ("process_pwd", "run_command", {"command": "pwd", "timeout": 10}),
                ("process_background", "run_command", {"command": "sleep 28 && printf remote-background-ok", "timeout": 45, "run_in_background": True}),
                ("process_wait", "sleep", {"wait_runcommand_id": (results.get("process_background") or {}).get("command_id")}),
                ("process_open", "terminal_session", {"action": "open", "session_name": "fixture"}),
                ("process_input", "terminal_input", {"session_name": "fixture", "command": "pwd", "output_wait": 2}),
                ("process_snapshot", "terminal_snapshot", {"session_name": "fixture", "lines": 20}),
                ("process_close", "terminal_session", {"action": "close", "session_name": "fixture"}),
            )
            for call, tool, args in calls:
                if call not in results:
                    self.tool_call(tool, {**args, "intent": "验证目标进程会话"}, call)
                    return
            self.answer("remote process flow observed")
        elif user in {"REMOTE_FOREGROUND_CANCEL", "REMOTE_BACKGROUND_CANCEL"}:
            if user in results:
                self.answer("process cancellation fixture launched")
            else:
                foreground = user == "REMOTE_FOREGROUND_CANCEL"
                label = "foreground" if foreground else "background"
                self.tool_call("run_command", {"command":f"printf '%s' \"$$\" > {label}.pid && exec /bin/sleep 70",
                    "modified_files":[f"{label}.pid"],"timeout":80,"run_in_background":not foreground,
                    "intent":"启动可取消的合成进程"}, user)
        elif user == "REMOTE_PROCESS_NOTICE":
            if "process_notice_command" in results:
                self.answer("remote process queued")
            else:
                self.tool_call("run_command", {"command": "sleep 12 && printf remote-idle-notice-ok", "timeout": 25,
                    "run_in_background": True, "intent": "验证后台通知"}, "process_notice_command")
        elif user == "BROWSER_SENSITIVE":
            if "sensitive_snapshot" not in results:
                self.tool_call("browser_snapshot", {"intent": "查看目标登录框"}, "sensitive_snapshot")
            elif "eval_rejected" not in results:
                self.tool_call("browser_evaluate", {"function": "() => document.title", "intent": "验证拒绝脚本"}, "eval_rejected")
            elif "eval_approved" not in results:
                self.tool_call("browser_evaluate", {"function": "() => document.title", "intent": "读取测试网页标题"}, "eval_approved")
            elif "login_approved" not in results:
                snapshot = results["sensitive_snapshot"]["snapshot"]["text"]
                ref = re.search(r'Fixture password[^\n]*\[ref=(e\d+)\]', snapshot).group(1)
                self.tool_call("browser_fill_saved_login", {"password_target": ref, "intent": "填写合成测试账户"}, "login_approved")
            else:
                self.answer("remote explicit approvals observed")
        elif user == "BROWSER_DIALOG":
            if "dialog_snapshot" not in results:
                self.tool_call("browser_snapshot", {"intent": "确定弹窗按钮"}, "dialog_snapshot")
            elif "dialog_click" not in results:
                snapshot = results["dialog_snapshot"]["snapshot"]["text"]
                ref = re.search(r'Target fixture dialog[^\n]*\[ref=(e\d+)\]', snapshot).group(1)
                self.tool_call("browser_click", {"target": ref, "element": "Target fixture dialog", "intent": "打开测试弹窗"}, "dialog_click")
            elif "dialog_accept" not in results:
                self.tool_call("browser_handle_dialog", {"accept": True, "intent": "确认目标站点弹窗"}, "dialog_accept")
            else:
                self.answer("remote confirmation observed")
        elif user in {"BROWSER_OTHER_STORAGE", "BROWSER_FRESH_STORAGE"}:
            if user not in results:
                self.tool_call("browser_navigate", {"url": self.server.browser_url, "intent": "检查目标机共享 Cookie"}, user)
            elif "close_other_tab" not in results:
                self.tool_call("browser_tabs", {"action": "close", "tab_id": results[user]["tab"]["id"], "intent": "关闭测试标签"}, "close_other_tab")
            else:
                self.answer("checked shared browser storage")
        elif user == "BROWSER_RESUMED_STORAGE":
            if user not in results:
                self.tool_call("browser_navigate", {"action": "reload", "intent": "检查恢复的 Cookie"}, user)
            else:
                self.answer("checked restored browser storage")
        elif user == BROWSER_FILE_PROBE:
            calls = (
                ("file_open", "browser_navigate", {"url": self.server.browser_file_url}),
                ("file_snapshot", "browser_snapshot", {}),
                ("file_reload", "browser_navigate", {"action": "reload"}),
                ("leave_file", "browser_navigate", {"url": self.server.browser_url}),
                ("file_back", "browser_navigate", {"action": "back"}),
                ("file_denied", "browser_tabs", {"action": "new", "url": self.server.browser_forbidden_url}),
            )
            for call, tool, args in calls:
                if call not in results:
                    self.tool_call(tool, {**args, "intent": "核对目标文件权限"}, call)
                    return
            self.answer("remote file navigation observed")
        elif BROWSER_PROBE in user:
            if CALL_BROWSER_NAVIGATE not in results:
                self.tool_call("browser_navigate", {"url":self.server.browser_url,"intent":"打开目标机上的浏览器"}, CALL_BROWSER_NAVIGATE)
            elif CALL_BROWSER_CLICK not in results:
                snapshot = results[CALL_BROWSER_NAVIGATE]["snapshot"]["text"]
                ref = re.search(r'Target fixture button[^\n]*\[ref=(e\d+)\]', snapshot).group(1)
                call = CALL_BROWSER_CLICK if CALL_BROWSER_REJECT in results else CALL_BROWSER_REJECT
                self.tool_call("browser_click", {"target":ref,"element":"Target fixture button","intent":"点击测试网页按钮"}, call)
            elif CALL_BROWSER_SHOT not in results:
                self.tool_call("browser_take_screenshot", {"intent":"将截图保存在目标机"}, CALL_BROWSER_SHOT)
            elif CALL_BROWSER_TABS not in results:
                self.tool_call("browser_tabs", {"action":"list","intent":"列出本次远程会话的标签"}, CALL_BROWSER_TABS)
            else:
                self.answer("remote browser sequence observed")
        elif ARCHIVE_PROBE in user:
            if CALL_ARCHIVE not in results:
                self.tool_call("create_skill", {"source_dir": ARCHIVE_SOURCE, "intent": "归档 Host B 技能"}, CALL_ARCHIVE)
            elif CALL_ARCHIVE_READ not in results:
                self.tool_call("read_skill", {"skill_name": ARCHIVE_ID, "intent": "读取归档的技能"}, CALL_ARCHIVE_READ)
            elif CALL_SAVE not in results:
                url = f"http://127.0.0.1:{self.server.server_address[1]}/fixture-page"
                self.tool_call("save_webpage", {"url": url, "target_path": "saved-page.txt", "intent": "保存网页到 Host B"}, CALL_SAVE)
            elif CALL_VLM not in results:
                self.tool_call("vlm_analyze", {"path": "preview.png", "prompt": "Check the image", "intent": "读取目标项目图片"}, CALL_VLM)
            else:
                self.answer("remote archive, save and image sequence observed")
        elif PROBE not in user:
            self.answer("remote knowledge fixture observed an unrelated request")
        elif CALL_LIST not in results:
            self.tool_call(
                fixture.LIST,
                {"intent": "列出 Host B 已开放的远程工作区"},
                CALL_LIST,
            )
        elif CALL_CONNECT not in results:
            self.tool_call(
                fixture.CONNECT,
                {
                    "intent": "连接 Host B 的远程工作区",
                    "target": connect.first_target(results[CALL_LIST]),
                },
                CALL_CONNECT,
            )
        elif CALL_SEARCH_SKILLS not in results:
            self.tool_call(
                "search_skills",
                {
                    "intent": "检索远程技能",
                    "keywords": [SEARCH_SKILL_KEYWORD],
                    "max_results": 2,
                },
                CALL_SEARCH_SKILLS,
            )
        elif CALL_READ_SKILL not in results:
            self.tool_call(
                "read_skill",
                {"intent": "读取远程技能全文", "skill_name": SKILL_ID},
                CALL_READ_SKILL,
            )
        elif CALL_SEARCH_MEMORY not in results:
            self.tool_call(
                "search_project_memory",
                {
                    "intent": "检索远程项目记忆",
                    "keywords": [SEARCH_MEMORY_KEYWORD],
                    "max_results": 2,
                },
                CALL_SEARCH_MEMORY,
            )
        elif CALL_RECALL_MEMORY not in results:
            self.tool_call(
                "recall_project_memory",
                {"intent": "读取远程专题全文", "name": MEMORY_NAME},
                CALL_RECALL_MEMORY,
            )
        else:
            self.answer("remote knowledge sequence observed")

    def answer(self, text: str) -> None:
        answer_chunk(self, {"content": text}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def tool_call(self, name: str, arguments: dict, call_id: str) -> None:
        if name.startswith('browser_') and name != 'browser_use':
            params = dict(arguments)
            arguments = {'intent': params.pop('intent', '验证远程浏览器'),
                         'action': name.removeprefix('browser_'), 'arguments': params}
            name = 'browser_use'
        with self.server.lock:
            self.server.calls.append(
                {
                    "user": self._user,
                    "name": name,
                    "arguments": arguments,
                    "call_id": call_id,
                }
            )
        answer_chunk(
            self,
            {
                "tool_calls": [
                    {
                        "index": 0,
                        "id": call_id,
                        "type": "function",
                        "function": {
                            "name": name,
                            "arguments": json.dumps(arguments, ensure_ascii=False),
                        },
                    }
                ]
            },
        )
        answer_chunk(self, {}, "tool_calls")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def log_message(self, *_args) -> None:
        pass


class KnowledgeServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, KnowledgeModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []
        self.children_continue = threading.Event()


def memory_namespace(workspace: Path) -> str:
    """Mirror ``knowledge::topics::workspace_namespace`` for fixture setup."""

    canonical = workspace.resolve()
    slug = ""
    separator = False
    for character in canonical.name:
        if character.isalnum() or character in "_.-":
            slug += character
            separator = False
        elif not separator:
            slug += "-"
            separator = True
    slug = slug.strip(".-")[:48] or "workspace"
    digest = hashlib.sha256(str(canonical).encode("utf-8")).hexdigest()
    return f"{slug}-{digest[:16]}"


def write_skill(workspace: Path, marker: str) -> None:
    folder = workspace / ".astrion" / "skills" / SKILL_ID
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "SKILL.md").write_text(
        "---\n"
        "name: Shared Remote Skill\n"
        f"description: {marker} shared skill\n"
        "---\n"
        f"{SEARCH_SKILL_KEYWORD} {marker}\n"
        "This skill belongs to exactly one fixture workspace.\n",
        encoding="utf-8",
    )


def write_memory(workspace: Path, data: Path, marker: str) -> None:
    topics = data / "memory" / memory_namespace(workspace) / "topics"
    topics.mkdir(parents=True, exist_ok=True)
    (topics / f"{MEMORY_NAME}.md").write_text(
        "---\n"
        "name: Shared Remote Topic\n"
        f"description: {marker} shared memory\n"
        "---\n"
        f"{SEARCH_MEMORY_KEYWORD} {marker}\n"
        "This memory belongs to exactly one fixture workspace.\n",
        encoding="utf-8",
    )


def seed_workspace(
    workspace: Path, data: Path, skill_marker: str, memory_marker: str
) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    data.mkdir(parents=True, exist_ok=True)
    write_skill(workspace, skill_marker)
    write_memory(workspace, data, memory_marker)


def assert_result(result: dict | None, *, b_marker: str, a_marker: str, label: str) -> str:
    assert isinstance(result, dict), (label, result)
    assert result.get("success") is True, (label, result)
    encoded = json.dumps(result, ensure_ascii=False)
    assert b_marker in encoded, (label, "missing B marker", result)
    assert a_marker not in encoded, (label, "leaked A marker", result)
    return encoded


def run_acceptance(root: Path, evidence: Path | None = None, browser: bool = False, processes: bool = False, children: bool = False) -> list[str]:
    host_binary = Path(
        os.environ.get(
            "ASTRION_HEADLESS_BIN",
            ROOT / "backend-rust" / "target" / "debug" / "astrion-headless",
        )
    ).resolve()
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    assert host_binary.is_file() and os.access(host_binary, os.X_OK), host_binary
    assert relay_binary is not None, "Relay binary not found"
    base.step(f"Host binary: {host_binary}")
    base.step(f"Relay binary: {relay_binary}")

    process_logs = root / "process-logs"
    process_logs.mkdir(parents=True, exist_ok=True)
    env = base.fixture_environment(root)
    for key in base.DESKTOP_ENV_KEYS:
        env.pop(key, None)
    assert "ASTRION_DESKTOP_VERSION" not in env
    static = ROOT / "static"
    assert (static / "index.html").is_file(), "built frontend is missing"

    hosts: dict[str, dict] = {}
    for key, label, name in (("a", LABEL_A, HOST_A_NAME), ("b", LABEL_B, HOST_B_NAME)):
        home = root / f"home-{key}"
        data = root / f"data-{key}"
        logs = root / f"logs-{key}"
        workspace = root / f"workspace-{key}"
        catalog = root / f"config-{key}" / "host_workspaces.json"
        for directory_path in (home, data, logs, workspace, catalog.parent):
            directory_path.mkdir(parents=True, exist_ok=True)
        temporary = home / "tmp"
        temporary.mkdir(exist_ok=True)
        host_env = {
            **env,
            "HOME": str(home),
            "TMPDIR": str(temporary),
            "XDG_CACHE_HOME": str(home / ".cache"),
            "XDG_CONFIG_HOME": str(home / ".config"),
            "XDG_DATA_HOME": str(home / ".local/share"),
            "XDG_STATE_HOME": str(home / ".local/state"),
            "USERPROFILE": str(home),
            "ASTRION_DATA_ROOT": str(root / f"astrion-{key}"),
            "DATA_DIR": str(data),
            "LOGS_DIR": str(logs),
            "HOST_WORKSPACES_FILE": str(catalog),
            "DEFAULT_PROJECT_PATH": str(workspace),
            "HOST_PROJECT_PATH": str(workspace),
            "ASTRION_DESKTOP_STOP_STDIN": "1",
        }
        if browser and not processes and not children:
            host_env["HOST_SANDBOX_ENABLED"] = "0"
        hosts[key] = {
            "label": label,
            "name": name,
            "home": home,
            "data": data,
            "logs": logs,
            "workspace": workspace,
            "catalog": catalog,
            "env": host_env,
        }

    fixture.write_catalog(
        hosts["a"]["catalog"], "default", [("default", LABEL_A, hosts["a"]["workspace"])]
    )
    fixture.write_catalog(
        hosts["b"]["catalog"], "default", [("default", LABEL_B, hosts["b"]["workspace"])]
    )

    seed_workspace(
        hosts["a"]["workspace"],
        hosts["a"]["data"],
        A_SKILL_MARKER,
        A_MEMORY_MARKER,
    )
    seed_workspace(
        hosts["b"]["workspace"],
        hosts["b"]["data"],
        B_SKILL_MARKER,
        B_MEMORY_MARKER,
    )
    assert A_SKILL_MARKER in (hosts["a"]["workspace"] / ".astrion/skills" / SKILL_ID / "SKILL.md").read_text()
    assert B_SKILL_MARKER in (hosts["b"]["workspace"] / ".astrion/skills" / SKILL_ID / "SKILL.md").read_text()

    tls = base.TlsAuthority(root / "tls")
    env.update(
        {
            "ASTRION_RESOURCE_ROOT": str(ROOT),
            "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
            "NO_PROXY": "localhost,127.0.0.1,::1",
        }
    )
    for host in hosts.values():
        host["env"].update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
            }
        )

    provider = KnowledgeServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")
    hosts["a"]["env"].update({"OCR_API_BASE_URL": endpoint.removesuffix("/chat/completions"), "OCR_MODEL_ID": "fixture-ocr", "OCR_API_KEY": "fixture-only"})

    relay_process = None
    relay_log = process_logs / "relay.log"
    proxy = None
    host_processes: dict[str, object] = {}
    evidence_lines: list[str] = []
    try:
        relay, proxy, relay_process, relay_log, invite, relay_origin = connect.start_local_relay(
            root, env, tls, process_logs
        )
        base.step(f"Relay listening on loopback HTTP {proxy.port}")
        registered = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD, "invite": invite},
        ).json()
        assert registered.get("ok") is True, registered
        logged_in = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD},
        ).json()
        assert logged_in.get("ok") is True, logged_in
        evidence_lines.append("relay_synthetic_account=ok")

        for key in ("a", "b"):
            host = hosts[key]
            process, direct, token = fixture.start_host(
                host_binary,
                host["env"],
                data=host["data"],
                workspace=host["workspace"],
                static=static,
                label=host["label"],
                log=process_logs / f"host-{key}.log",
                endpoint=endpoint,
                model_base_url=f"http://127.0.0.1:{model_port}/v1",
                desktop_bridge=browser and key == "b",
            )
            host_processes[key] = process
            host["direct"] = direct
            host["csrf"] = token
            before = direct.request("GET", "/api/remote/device").json()
            assert before.get("device") is None, (host["label"], before)
            host["device_id"] = fixture.base_pair(
                relay, direct, token, relay_origin, host["name"]
            )
            base.step(f"{host['label']} paired")
        for key in ("a", "b"):
            fixture.wait_for(
                f"{hosts[key]['label']} Relay online",
                lambda key=key: fixture._online(relay, hosts[key]["device_id"]),
                timeout=60,
            )
        evidence_lines.append("two_real_hosts_paired_online=ok")
        base.step("Both real Hosts are approved and online")

        assert fixture.share_status(hosts["b"], "default")["enabled"] is False
        assert fixture.directory(hosts["a"]) == []
        fixture.set_share(hosts["b"], "default", True)
        listed = fixture.wait_directory(
            hosts["a"],
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B
            and rows[0].get("device") == hosts["b"]["device_id"],
            "Host B opened workspace publication",
        )
        assert LABEL_A not in json.dumps(listed, ensure_ascii=False), listed
        evidence_lines.append("host_b_open_workspace_visible=ok")
        base.step("Host A sees Host B's opened workspace")

        prefs = hosts["a"]["data"] / "personalization.json"
        settings = json.loads(prefs.read_text())
        settings["webpage_direct_extract_domains"] = ["127.0.0.1"]
        settings["webpage_direct_extract_enabled"] = True
        if children:
            settings["sub_agent_model_low"] = hosts["a"]["direct"].model_key
        base.write_json(prefs, settings)
        conversation = fixture.create_conversation(hosts["a"], network_permission="full")
        rows = fixture.category_rows(hosts["a"], conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        fixture.set_category(hosts["a"], conversation, True)
        base.step("remote_workspace category enabled for the probe conversation")

        task_id = connect.start_probe(hosts["a"], conversation, PROBE)
        pending = connect.pending_connect_approval(hosts["a"], conversation, timeout=60)
        assert pending.get("approval_type") == "remote_workspace", pending
        assert pending.get("tool_name") == fixture.CONNECT, pending
        connect.decide_connect_approval(hosts["a"], pending, "approved", remember=browser or children)
        state = connect.wait_task(hosts["a"], task_id, timeout=180)
        assert state.get("status") == "succeeded", state

        record = next(item for item in provider.requests if item["user"] == PROBE)
        for name in (
            "search_skills",
            "read_skill",
            "search_project_memory",
            "recall_project_memory",
        ):
            assert name in record["tools"], (name, record["tools"])
        calls = [item for item in provider.calls if item["user"] == PROBE]
        assert [item["call_id"] for item in calls] == [
            CALL_LIST,
            CALL_CONNECT,
            CALL_SEARCH_SKILLS,
            CALL_READ_SKILL,
            CALL_SEARCH_MEMORY,
            CALL_RECALL_MEMORY,
        ], calls

        def result(call_id: str) -> dict:
            return fixture.wait_result(provider, call_id, PROBE)

        skill_search = result(CALL_SEARCH_SKILLS)
        encoded = assert_result(
            skill_search,
            b_marker=B_SKILL_MARKER,
            a_marker=A_SKILL_MARKER,
            label="search_skills",
        )
        assert skill_search.get("count", 0) >= 1, skill_search
        assert SEARCH_SKILL_KEYWORD in encoded, skill_search

        skill_read = result(CALL_READ_SKILL)
        assert_result(
            skill_read,
            b_marker=B_SKILL_MARKER,
            a_marker=A_SKILL_MARKER,
            label="read_skill",
        )
        assert skill_read.get("skill_id") == SKILL_ID, skill_read

        memory_search = result(CALL_SEARCH_MEMORY)
        encoded = assert_result(
            memory_search,
            b_marker=B_MEMORY_MARKER,
            a_marker=A_MEMORY_MARKER,
            label="search_project_memory",
        )
        assert memory_search.get("count", 0) >= 1, memory_search
        assert SEARCH_MEMORY_KEYWORD in encoded, memory_search

        memory_read = result(CALL_RECALL_MEMORY)
        assert_result(
            memory_read,
            b_marker=B_MEMORY_MARKER,
            a_marker=A_MEMORY_MARKER,
            label="recall_project_memory",
        )
        assert memory_read.get("memory_name") == MEMORY_NAME, memory_read
        assert str(hosts["b"]["data"]) in json.dumps(memory_read, ensure_ascii=False), memory_read
        assert str(hosts["a"]["data"]) not in json.dumps(memory_read, ensure_ascii=False), memory_read

        draft = hosts["b"]["workspace"] / ARCHIVE_SOURCE
        draft.mkdir(parents=True)
        draft_text = f"---\nname: {ARCHIVE_ID}\ndescription: Host B target archive\n---\n{B_SKILL_MARKER}\n"
        (draft / "SKILL.md").write_text(draft_text, encoding="utf-8")
        (hosts["b"]["workspace"] / "preview.png").write_bytes(IMAGE_B)
        (hosts["a"]["workspace"] / "preview.png").write_bytes(b"A file with same name")
        archive_task = connect.start_probe(hosts["a"], conversation, ARCHIVE_PROBE)
        approval = approval_fixture.wait_tool_approval(hosts["a"], provider, conversation, CALL_ARCHIVE, "create_skill", ARCHIVE_PROBE)
        assert approval["preview"]["remote_source"]["workspace"] == LABEL_B, approval
        approval_fixture.decide_approval(hosts["a"], approval, "approved")
        approval = approval_fixture.wait_tool_approval(hosts["a"], provider, conversation, CALL_SAVE, "write_file", ARCHIVE_PROBE, timeout=100)
        assert approval["arguments"]["file_path"] == "saved-page.txt", approval
        approval_fixture.decide_approval(hosts["a"], approval, "approved")
        state = connect.wait_task(hosts["a"], archive_task, timeout=180)
        assert state.get("status") == "succeeded", state
        archived_result = fixture.wait_result(provider, CALL_ARCHIVE, ARCHIVE_PROBE)
        assert archived_result["success"] is True, archived_result
        library_path = root / "astrion-b" / "host" / "agentskills" / ARCHIVE_ID / "SKILL.md"
        assert library_path.read_text() == draft_text and not draft.exists()
        read_back = fixture.wait_result(provider, CALL_ARCHIVE_READ, ARCHIVE_PROBE)
        assert read_back["success"] is True and B_SKILL_MARKER in read_back["content"], read_back
        saved = fixture.wait_result(provider, CALL_SAVE, ARCHIVE_PROBE)
        assert saved["success"] is True and "history_error" not in saved, saved
        assert (hosts["b"]["workspace"] / "saved-page.txt").read_text() == PAGE_TEXT
        assert not (hosts["a"]["workspace"] / "saved-page.txt").exists()
        analyzed = fixture.wait_result(provider, CALL_VLM, ARCHIVE_PROBE)
        assert analyzed["success"] is True and analyzed["content"] == VLM_RESULT, analyzed
        evidence_lines.extend(["host_b_skill_archive_and_read=ok", "page_saved_in_b_only=ok", "vlm_received_b_image_bytes=ok"])
        host = hosts["a"]
        workflow = {
            "name": WORKFLOW_NAME, "description": "Remote routing fixture", "reviewMode": "readonly",
            "endConditions": "Second stage is reached", "maxStageRounds": 8,
            "nodes": [
                {"id": "start", "kind": "start", "next": "draft"},
                {"id": "draft", "kind": "stage", "name": "Draft", "goal": "Prepare", "next": "choice"},
                {"id": "choice", "kind": "branch", "name": "Choose", "next": [
                    {"target": "next", "condition": "Proceed"}, {"target": "finish", "condition": "Finish"},
                ]},
                {"id": "next", "kind": "stage", "name": "Next", "goal": "Review routing", "next": "finish"},
                {"id": "finish", "kind": "end", "name": "Done"},
            ],
        }
        saved_workflow = host["direct"].request(
            "PUT", f"/api/workflows/{WORKFLOW_NAME}?workspace_id=default", {"workflow": workflow},
            headers={"X-CSRF-Token": host["csrf"]},
        ).json()
        assert saved_workflow["ok"] is True, saved_workflow
        workflow_task = connect.start_probe(host, conversation, WORKFLOW_PROBE)
        assert connect.wait_task(host, workflow_task, timeout=100)["status"] == "succeeded"
        for tool, _ in WORKFLOW_CALLS:
            outcome = fixture.wait_result(provider, f"remote_{tool}", WORKFLOW_PROBE)
            assert outcome["success"] is True and "remote_source" not in outcome, (tool, outcome)
        assert not (hosts["b"]["data"] / "workflow_states" / conversation).exists()
        evidence_lines.append("controller_workflow_transitions_while_connected=ok")
        if processes:
            host = hosts["a"]
            for category in ("terminal_command", "terminal_realtime"):
                configured = host["direct"].request(
                    "POST", f"/api/tool-settings?workspace_id=default&conversation_id={conversation}",
                    {"category": category, "enabled": True}, headers={"X-CSRF-Token": host["csrf"]},
                ).json()
                assert configured.get("success") is True, configured
            probe = "REMOTE_PROCESS_PROBE"
            work = connect.start_probe(host, conversation, probe)
            first = fixture.wait_result(provider, "process_pwd", probe)
            assert first["success"] is True and str(hosts["b"]["workspace"]) in first["output"], first
            for call, tool in (("process_background", "run_command"), ("process_open", "terminal_session"), ("process_close", "terminal_session")):
                approval = approval_fixture.wait_tool_approval(host, provider, conversation, call, tool, probe, timeout=80)
                assert approval["preview"]["remote_source"]["binding"], approval
                approval_fixture.decide_approval(host, approval, "approved")
            assert connect.wait_task(host, work, timeout=180)["status"] == "succeeded"
            completed = fixture.wait_result(provider, "process_wait", probe)
            assert completed["success"] is True and "remote-background-ok" in completed["result"]["output"], completed
            for call in ("process_input", "process_snapshot"):
                result = fixture.wait_result(provider, call, probe)
                assert result["success"] is True and str(hosts["b"]["workspace"]) in result["output"], result
            assert fixture.wait_result(provider, "process_close", probe)["success"]
            evidence_lines.extend(["remote_process_foreground_cwd=ok", "remote_process_background_wait=ok", "remote_terminal_open_input_snapshot_close=ok"])
            probe = "REMOTE_PROCESS_NOTICE"
            task = connect.start_probe(host, conversation, probe)
            approval = approval_fixture.wait_tool_approval(host, provider, conversation, "process_notice_command", "run_command", probe, timeout=80)
            approval_fixture.decide_approval(host, approval, "approved")
            command = fixture.wait_result(provider, "process_notice_command", probe)
            command_id = command["command_id"]
            query = f"workspace_id=default&conversation_id={conversation}"
            records = host["direct"].request("GET", f"/api/background_commands?{query}").json()
            assert any(row.get("command_id") == command_id for row in records["data"]), records
            assert connect.wait_task(host, task, timeout=90)["status"] == "succeeded"
            deadline = time.monotonic() + 65
            while time.monotonic() < deadline:
                detail = host["direct"].request("GET", f"/api/background_commands/{command_id}?{query}").json()["data"]
                if detail["status"] == "completed" and not detail["notice_pending"]:
                    break
                time.sleep(1)
            else:
                raise AssertionError("Remote background completion was not acknowledged")
            assert detail["output"] == "remote-idle-notice-ok", detail
            messages = host["direct"].request("GET", f"/api/conversations/{conversation}/messages?workspace_id=default").json()["data"]["messages"]
            matching = [item for item in messages if (item.get("metadata") or {}).get("command_id") == command_id]
            assert len(matching) == 1 and "remote-idle-notice-ok" in matching[0]["content"], matching
            evidence_lines.append("remote_background_rest_and_durable_notice=ok")
            fixture.wait_for("background notice follow-up task finished", lambda: not any(
                row["conversation_id"] == conversation for row in host["direct"].request(
                    "GET", "/api/tasks?workspace_id=default&status=active").json()["data"]), timeout=90)

            for foreground in (True, False):
                label = "foreground" if foreground else "background"
                probe = f"REMOTE_{label.upper()}_CANCEL"
                task = connect.start_probe(host, conversation, probe)
                approval = approval_fixture.wait_tool_approval(host, provider, conversation, probe, "run_command", probe, timeout=80)
                approval_fixture.decide_approval(host, approval, "approved")
                pid_file = hosts["b"]["workspace"] / f"{label}.pid"
                fixture.wait_for(f"{label} target process", lambda: pid_file.exists() and pid_file.stat().st_size > 0, timeout=35)
                pid = int(pid_file.read_text())
                if foreground:
                    stopped = host["direct"].request("POST", f"/api/tasks/{task}/cancel?workspace_id=default", {},
                        headers={"X-CSRF-Token":host["csrf"]}).json()
                    assert stopped["success"] is True, stopped
                else:
                    started = fixture.wait_result(provider, probe, probe)
                    assert started["background_task_created"] is True, started
                    cancel_path = f"/api/background_commands/{started['command_id']}/cancel?{query}"
                    stopped = host["direct"].request("POST", cancel_path, {}, headers={"X-CSRF-Token":host["csrf"]}).json()
                    assert stopped["success"] is True and stopped["data"]["status"] == "cancelled", stopped
                def reaped():
                    try:
                        os.kill(pid, 0)
                        return False
                    except ProcessLookupError:
                        return True
                fixture.wait_for(f"{label} process reaped on target", reaped, timeout=30)
                finished = connect.wait_task(host, task, timeout=70, allow_failure=foreground)
                if foreground: assert finished["status"] in ("stopped", "cancelled"), finished
                evidence_lines.append(f"remote_{label}_cancel_reaped_target_process=ok")

        if children:
            host = hosts["a"]
            message = "REMOTE_CHILDREN_CREATE"
            (hosts["b"]["workspace"] / "child-root.txt").write_text("B-only workspace root")
            task = connect.start_probe(host, conversation, message)
            for name in ("child-a", "child-b"):
                child = fixture.wait_result(provider, name, message)
                assert child["success"] is True and child["remote_source"]["workspace"] == LABEL_B, child
            assert connect.wait_task(host, task, timeout=90)["status"] == "succeeded"
            task = connect.start_probe(host, conversation, "BROWSER_PAUSE")
            assert connect.wait_task(host, task, timeout=90)["status"] == "succeeded"
            assert fixture.wait_result(provider, "BROWSER_PAUSE", "BROWSER_PAUSE")["previous_resources"] == "paused"
            provider.children_continue.set()
            for name in ("child-a", "child-b"):
                target = hosts["b"]["workspace"] / name
                deadline = time.monotonic() + 100
                while time.monotonic() < deadline:
                    with provider.lock:
                        outcomes = [row["results"].get(f"{name}_cwd") for row in provider.requests if f"REMOTE_CHILD_FIXTURE {name}" in row["user"]]
                    if any(outcomes): break
                    time.sleep(1)
                with provider.lock:
                    read = next(row["results"][f"{name}_root_read"] for row in provider.requests
                        if f"REMOTE_CHILD_FIXTURE {name}" in row["user"] and f"{name}_root_read" in row["results"])
                assert read["success"] is True and read["content"] == "B-only workspace root", read
                assert (target / "child.txt").read_text() == name
                assert any(result and result["success"] and str(target) in result["output"] for result in outcomes), outcomes
                assert not (host["workspace"] / name).exists()
            grants = host["direct"].request("GET", "/api/remote/device").json()["grants"]
            grant = next(item for item in grants if item["workspace_name"] == LABEL_B)
            host["direct"].request("DELETE", f"/api/remote/device/grants/{grant['id']}", headers={"X-CSRF-Token":host["csrf"]})
            rows = host["direct"].request("GET", f"/api/sub_agents?workspace_id=default&conversation_id={conversation}").json()["data"]
            assert len(rows) == 2 and all(row["status"] == "terminated" for row in rows), rows
            evidence_lines.extend(["remote_two_children_pinned_after_parent_pause=ok", "remote_children_read_shared_root_at_working_dir_write=ok", "remote_paused_children_terminated_on_grant_revoke=ok"])

        if browser:
            host = hosts["a"]
            provider.browser_url = (hosts["b"]["data"] / "browser-fixture-url").read_text()
            browser_settings = f"/api/browser-tools?workspace_id=default&conversation_id={conversation}"
            state = host["direct"].request("GET", browser_settings).json()
            assert state["supported"] is True and state["enabled"] is False, state
            state = host["direct"].request("POST", browser_settings, {"enabled":True}, headers={"X-CSRF-Token":host["csrf"]}).json()
            assert state["enabled"] is True, state
            browser_task = connect.start_probe(host, conversation, BROWSER_PROBE)
            nav = fixture.wait_result(provider, CALL_BROWSER_NAVIGATE, BROWSER_PROBE)
            assert nav["success"] is True, nav
            assert "Viewport 1280 × 800" in nav["snapshot"]["text"], nav
            assert nav["tab"]["title"] == "Remote Desktop Browser Fixture", nav
            assert "Target host cookie present" in nav["snapshot"]["text"], nav
            rejected = approval_fixture.wait_tool_approval(host, provider, conversation, CALL_BROWSER_REJECT, "browser_click", BROWSER_PROBE, timeout=60)
            assert rejected["preview"]["browser_url"] == provider.browser_url, rejected
            approval_fixture.decide_approval(host, rejected, "rejected")
            approval = approval_fixture.wait_tool_approval(host, provider, conversation, CALL_BROWSER_CLICK, "browser_click", BROWSER_PROBE, timeout=60)
            approval_fixture.decide_approval(host, approval, "approved")
            state = connect.wait_task(host, browser_task, timeout=180)
            assert state["status"] == "succeeded", state
            assert fixture.wait_result(provider, CALL_BROWSER_REJECT, BROWSER_PROBE)["success"] is False
            click = fixture.wait_result(provider, CALL_BROWSER_CLICK, BROWSER_PROBE)
            assert click["success"] is True and "Target button clicked" in click["snapshot"]["text"], click
            assert "Session cookie present" in click["snapshot"]["text"], click
            screenshot = fixture.wait_result(provider, CALL_BROWSER_SHOT, BROWSER_PROBE)
            assert screenshot["success"] is True and "image_base64" not in screenshot, screenshot
            assert (hosts["b"]["workspace"] / screenshot["screenshot_path"]).read_bytes().startswith(b"\x89PNG")
            assert not (host["workspace"] / screenshot["screenshot_path"]).exists()
            tabs = fixture.wait_result(provider, CALL_BROWSER_TABS, BROWSER_PROBE)
            assert [item["url"] for item in tabs["tabs"]] == [provider.browser_url], tabs
            open_record = next(item for item in provider.requests if item["user"] == BROWSER_PROBE)
            browser_tools = {name for name in open_record["tools"] if name.startswith("browser_")}
            assert browser_tools == {"browser_use"}, browser_tools
            def probe(target_conversation, message):
                task = connect.start_probe(host, target_conversation, message)
                outcome = connect.wait_task(host, task, timeout=100)
                assert outcome["status"] == "succeeded", outcome
                return fixture.wait_result(provider, message, message)

            def tabs_on(target_conversation, message):
                settings = f"/api/browser-tools?workspace_id=default&conversation_id={target_conversation}"
                state = host["direct"].request("POST", settings, {"enabled":True}, headers={"X-CSRF-Token":host["csrf"]}).json()
                assert state["enabled"] is True, state
                result = probe(target_conversation, message)
                assert result["success"] is True, result
                return result["tabs"]

            dialog_task = connect.start_probe(host, conversation, "BROWSER_DIALOG")
            for call, tool in (("dialog_click", "browser_click"), ("dialog_accept", "browser_handle_dialog")):
                approval = approval_fixture.wait_tool_approval(host, provider, conversation, call, tool, "BROWSER_DIALOG", timeout=65)
                assert approval["preview"]["browser_url"] == provider.browser_url, approval
                approval_fixture.decide_approval(host, approval, "approved")
            assert connect.wait_task(host, dialog_task, timeout=120)["status"] == "succeeded"
            dialog = fixture.wait_result(provider, "dialog_accept", "BROWSER_DIALOG")
            assert dialog["success"] is True and "Target confirmation accepted" in dialog["snapshot"]["text"], dialog
            evidence_lines.append("remote_browser_dialog_approval_and_accept=ok")

            special = "BROWSER_SENSITIVE"
            sensitive_task = connect.start_probe(host, conversation, special)
            for call, tool, decision in (("eval_rejected", "browser_evaluate", "rejected"),
                    ("eval_approved", "browser_evaluate", "approved"),
                    ("login_approved", "browser_fill_saved_login", "approved")):
                approval = approval_fixture.wait_tool_approval(host, provider, conversation, call, tool, special, timeout=65, approval_type="browser_action")
                assert approval["approval_type"] == "browser_action" and approval["human_approval_required"] is True, approval
                assert approval["preview"]["browser_url"] == provider.browser_url, approval
                approval_fixture.decide_approval(host, approval, decision)
            assert connect.wait_task(host, sensitive_task, timeout=120)["status"] == "succeeded"
            assert fixture.wait_result(provider, "eval_rejected", special)["error_code"] == "approval_rejected"
            assert fixture.wait_result(provider, "eval_approved", special)["result"] == "Remote Desktop Browser Fixture"
            login = fixture.wait_result(provider, "login_approved", special)
            assert login["success"] is True and "Password filled" in login["snapshot"]["text"]
            assert "SyntheticFixtureSecret" not in json.dumps(login)
            evidence_lines.append("remote_browser_evaluate_and_saved_login_each_approved=ok")

            paused = probe(conversation, "BROWSER_PAUSE")
            assert paused["previous_resources"] == "paused", paused
            other = fixture.create_conversation(host, network_permission="full")
            fixture.set_category(host, other, True)
            fresh = probe(other, "BROWSER_CONNECT_OTHER")
            assert fresh["connection_state"] == "new", fresh
            assert tabs_on(other, "BROWSER_OTHER_TABS") == []
            other_storage = probe(other, "BROWSER_OTHER_STORAGE")
            assert "Session cookie present" in other_storage["snapshot"]["text"], other_storage
            resumed = probe(conversation, "BROWSER_RESUME")
            assert resumed["connection_state"] == "resumed", resumed
            assert [item["url"] for item in tabs_on(conversation, "BROWSER_RESUMED_TABS")] == [provider.browser_url]
            resumed_storage = probe(conversation, "BROWSER_RESUMED_STORAGE")
            assert "Session cookie present" in resumed_storage["snapshot"]["text"], resumed_storage
            destroyed = probe(conversation, "BROWSER_DESTROY")
            assert destroyed["previous_resources"] == "destroyed", destroyed
            released = hosts["b"]["data"] / "browser-fixture-released"
            wait_for("target browser released", lambda: released.is_file() and released.read_text() == "0", timeout=30)
            fresh = probe(conversation, "BROWSER_CONNECT_FRESH")
            assert fresh["connection_state"] == "new", fresh
            assert tabs_on(conversation, "BROWSER_FRESH_TABS") == []
            fresh_storage = probe(conversation, "BROWSER_FRESH_STORAGE")
            assert "Session cookie present" in fresh_storage["snapshot"]["text"], fresh_storage
            browser_file = hosts["b"]["workspace"] / "target browser page.html"
            outside_image = root / "outside both workspaces.png"
            outside_image.write_bytes(IMAGE_B)
            browser_file.write_text(
                "<title>Target file fixture</title><h1>Target browser file only</h1>"
                "<p id='outside'>Waiting for image</p>"
                f"<img src='{outside_image.as_uri()}' "
                "onload=\"document.querySelector('#outside').textContent='Outside image loaded'\" "
                "onerror=\"document.querySelector('#outside').textContent='Outside image blocked'\">"
            )
            (host["workspace"] / browser_file.name).write_text("<h1>Controller browser file only</h1>")
            forbidden = root / "outside both workspaces.html"
            forbidden.write_text("<h1>Outside browser file</h1>")
            provider.browser_file_url = browser_file.as_uri()
            provider.browser_forbidden_url = forbidden.as_uri()
            file_task = connect.start_probe(host, conversation, BROWSER_FILE_PROBE)
            assert connect.wait_task(host, file_task, timeout=120)["status"] == "succeeded"
            for call in ("file_open", "file_snapshot", "file_reload", "file_back"):
                result = fixture.wait_result(provider, call, BROWSER_FILE_PROBE)
                assert result["success"] is True and "Target browser file only" in result["snapshot"]["text"], result
                assert "Outside image blocked" in result["snapshot"]["text"], result
            denied = fixture.wait_result(provider, "file_denied", BROWSER_FILE_PROBE)
            assert denied["success"] is False, denied
            evidence_lines.extend(["remote_browser_file_snapshot_reload_back_and_boundary=ok", "remote_browser_shared_target_cookie_across_connections_and_destroy=ok"])
            evidence_lines.extend(windows_browser_probe.verify(
                hosts, conversation, provider, browser_file, connect, fixture, approval_fixture))

            released.unlink(missing_ok=True)
            relay_process.send_signal(signal.SIGSTOP)
            try:
                offline = probe(conversation, "BROWSER_DESTROY_OFFLINE")
                assert offline["previous_resources"] == "destroy_pending", offline
                assert not released.exists(), "The fixture unexpectedly released while Relay was stopped"
            finally:
                relay_process.send_signal(signal.SIGCONT)
            wait_for("pending target release delivered after Relay returns", lambda: released.is_file() and released.read_text() == "0", timeout=65)
            evidence_lines.append("remote_destroy_pending_during_relay_outage_and_delivered_after_recovery=ok")
            evidence_lines.extend(["remote_electron_native_viewport=1280x800", "remote_browser_approval_reject_then_click=ok", "remote_browser_screenshot_b_only=ok", "remote_pause_and_same_conversation_resume=ok", "remote_other_conversation_fresh_tabs=ok", "remote_explicit_destroy_and_reconnect_new=ok"])
            base.step("Real Electron browser on Host B passed viewport, approvals, screenshots, and session continuity")

        assert not provider.errors, provider.errors
        evidence_lines.extend(
            [
                "search_skills_remote_b_only=ok",
                "read_skill_remote_b_only=ok",
                "search_project_memory_remote_b_only=ok",
                "recall_project_memory_remote_b_only=ok",
                "host_a_local_markers_absent=ok",
                "fake_model_errors=0",
            ]
        )
        report = ["Astrion Remote two-Host knowledge routing E2E: PASS"] + evidence_lines
        if evidence is not None:
            evidence.parent.mkdir(parents=True, exist_ok=True)
            evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
        return report
    finally:
        for key, process in host_processes.items():
            base.stop_process(process, process_logs / f"host-{key}.log", f"Host {key.upper()}")
        if relay_process is not None:
            base.stop_process(relay_process, relay_log, "Relay")
        if proxy is not None:
            proxy.close()
        provider.shutdown()
        provider.server_close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true", help="keep the isolated temporary root")
    parser.add_argument("--evidence", type=Path, default=None)
    parser.add_argument("--processes", action="store_true", help="exercise target Host process and terminal tools")
    parser.add_argument("--children", action="store_true", help="verify pinned child execution after pause and revocation")
    parser.add_argument("--browser", action="store_true", help="run the real macOS Electron browser transport checks")
    args = parser.parse_args()
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    # Shared Cargo targets may be symlinked from a task worktree. Compare the
    # same canonical fixture paths that the production Host returns.
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-knowledge-", dir=TMP_ROOT)).resolve()
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    try:
        report = run_acceptance(root, evidence=args.evidence, browser=args.browser, processes=args.processes, children=args.children)
    except Exception:
        keep = True
        print(f"\nFAILED; isolated root kept for inspection: {root}", file=sys.stderr)
        traceback.print_exc()
        return 1
    finally:
        if not keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept isolated root: {root}", flush=True)
    print("\n".join(report), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
