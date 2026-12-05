#!/usr/bin/env python3
"""Host HTTP regression for the remote workspace tool-category defaults.

The scenario is deliberately HTTP-only against real ``astrion-headless``
processes with isolated temporary data, workspace and config directories:

1. a brand-new Host has ``remote_workspace`` disabled;
2. ``POST /api/personalization`` with
   ``enabled_tool_categories=["remote_workspace"]`` and an empty disabled list
   enables the draft and a newly created conversation;
3. an older conversation that explicitly disabled the category stays disabled;
4. manually disabling the category in the draft is inherited by the next
   conversation, while the following draft falls back to the global enabled
   state;
5. globally disabling the category again takes effect for a conversation that
   inherited the earlier global enabled state;
6. an admin ``forced_category_states.remote_workspace=false`` remains
   authoritative even when personalization asks to enable it.

Only local loopback sockets and temporary directories are used.  No production
credential, data path, account or Git state is touched.

Run with the Host binary supplied by the caller::

    ASTRION_HEADLESS_BIN=/path/to/astrion-headless \
    python3 -B test/2026-12-05_远程工作区默认工具/remote_default_tool_http.py \
        --evidence test/2026-12-05_远程工作区默认工具/remote_default_tool_http_evidence.txt

``ASTRION_HEADLESS_BIN`` is preferred; otherwise the worktree debug binary is
used.
"""
from __future__ import annotations

import argparse
import os
import shutil
import sys
import tempfile
import threading
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "test" / "2026-12-02_AstrionRemote"))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
CATEGORY = "remote_workspace"
ENABLED = "enabled_tool_categories"
DISABLED = "disabled_tool_categories"


def personalization(host: dict) -> dict:
    response = host["direct"].request(
        "GET", "/api/personalization?workspace_id=default"
    ).json()
    assert response.get("success") is True, response
    return response


def personalization_data(host: dict) -> dict:
    data = personalization(host).get("data")
    assert isinstance(data, dict), data
    return data


def category_rows(host: dict, conversation_id: str | None = None) -> dict[str, dict]:
    query = "?workspace_id=default"
    if conversation_id:
        query += "&conversation_id=" + conversation_id
    response = host["direct"].request("GET", "/api/tool-settings" + query).json()
    assert response.get("success") is True, response
    rows = response.get("categories")
    assert isinstance(rows, list), response
    return {row["id"]: row for row in rows if isinstance(row, dict) and "id" in row}


def category_row(
    host: dict, conversation_id: str | None, label: str
) -> dict:
    row = category_rows(host, conversation_id).get(CATEGORY)
    assert isinstance(row, dict), (label, category_rows(host, conversation_id))
    return row


def assert_category(
    host: dict, conversation_id: str | None, enabled: bool, label: str
) -> dict:
    row = category_row(host, conversation_id, label)
    assert row.get("enabled") is enabled, (label, row)
    return row


def set_global_categories(host: dict, enabled: list[str], disabled: list[str]) -> dict:
    response = host["direct"].request(
        "POST",
        "/api/personalization?workspace_id=default",
        {ENABLED: enabled, DISABLED: disabled},
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()
    assert response.get("success") is True, response
    data = response.get("data")
    assert isinstance(data, dict), response
    assert data.get(ENABLED) == enabled, data
    assert data.get(DISABLED) == disabled, data
    return response


def post_category(host: dict, conversation_id: str | None, enabled: bool):
    query = "?workspace_id=default"
    if conversation_id:
        query += "&conversation_id=" + conversation_id
    response = host["direct"].request(
        "POST",
        "/api/tool-settings" + query,
        {"category": CATEGORY, "enabled": enabled},
        headers={"X-CSRF-Token": host["csrf"]},
    )
    data = response.json()
    assert data.get("success") is True, data
    row = next(
        (item for item in data.get("categories", []) if item.get("id") == CATEGORY),
        None,
    )
    assert isinstance(row, dict), data
    assert row.get("enabled") is enabled, row
    return data


def start_fixture(
    root: Path,
    binary: Path,
    provider: fixture.RemoteToolServer,
    *,
    label: str,
    policy: dict | None = None,
) -> dict:
    scenario = root / label.lower().replace(" ", "-").replace("/", "-")
    env = base.fixture_environment(scenario)
    for key in base.DESKTOP_ENV_KEYS:
        env.pop(key, None)
    env.update(
        {
            "ASTRION_RESOURCE_ROOT": str(ROOT),
            "NO_PROXY": "localhost,127.0.0.1,::1",
        }
    )
    data = Path(env["DATA_DIR"])
    workspace = Path(env["HOST_PROJECT_PATH"])
    deploy = Path(env["DEPLOY_CONFIG_DIR"])
    data.mkdir(parents=True, exist_ok=True)
    workspace.mkdir(parents=True, exist_ok=True)
    fixture.write_catalog(
        deploy / "host_workspaces.json",
        "default",
        [("default", label, workspace)],
    )
    if policy is not None:
        base.write_json(data / "admin_policy.json", policy)
    process_logs = scenario / "process-logs"
    process_logs.mkdir(parents=True, exist_ok=True)
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    model_base_url = f"http://127.0.0.1:{model_port}/v1"
    static = ROOT / "static"
    assert (static / "index.html").is_file(), "built frontend is missing"
    process, direct, token = fixture.start_host(
        binary,
        env,
        data=data,
        workspace=workspace,
        static=static,
        label=label,
        log=process_logs / "host.log",
        endpoint=endpoint,
        model_base_url=model_base_url,
    )
    return {
        "label": label,
        "process": process,
        "log": process_logs / "host.log",
        "host": {"direct": direct, "csrf": token},
        "data": data,
        "workspace": workspace,
    }


def run_main_scenario(fixture_state: dict, evidence: list[str]) -> None:
    host = fixture_state["host"]
    data = personalization_data(host)
    assert data.get(ENABLED) in (None, []), data
    assert data.get(DISABLED) in (None, []), data
    assert_category(host, None, False, "fresh draft remote default")
    evidence.extend(
        [
            "fresh_config.enabled_tool_categories=[]",
            "fresh_config.disabled_tool_categories=[]",
            "fresh_draft.remote_workspace=false",
        ]
    )

    old = fixture.create_conversation(host)
    assert_category(host, old, False, "old conversation default")
    post_category(host, old, False)
    assert_category(host, old, False, "old conversation explicit false")
    evidence.append("old_conversation.explicit_false=ok")

    set_global_categories(host, [CATEGORY], [])
    assert_category(host, None, True, "draft after global enable")
    assert_category(host, old, False, "explicit false after global enable")
    opened = fixture.create_conversation(host)
    assert_category(host, opened, True, "new conversation after global enable")
    evidence.extend(
        [
            "global_enable.draft.remote_workspace=true",
            "global_enable.new_conversation.remote_workspace=true",
            "global_enable.explicit_false_stays=false",
        ]
    )

    post_category(host, None, False)
    assert_category(host, None, False, "draft manually disabled")
    closed = fixture.create_conversation(host)
    assert_category(host, closed, False, "conversation inherited draft false")
    assert_category(host, None, True, "next draft inherited global true")
    assert_category(host, opened, True, "previous global-inherited conversation true")
    evidence.extend(
        [
            "draft_manual_disable.remote_workspace=false",
            "draft_manual_disable.created_conversation.remote_workspace=false",
            "draft_manual_disable.next_draft.remote_workspace=true",
        ]
    )

    set_global_categories(host, [], [CATEGORY])
    assert_category(host, None, False, "draft after global disable")
    assert_category(host, opened, False, "global-inherited conversation after disable")
    assert_category(host, closed, False, "explicit false after global disable")
    assert_category(host, old, False, "older explicit false after global disable")
    after = fixture.create_conversation(host)
    assert_category(host, after, False, "new conversation after global disable")
    evidence.extend(
        [
            "global_disable.draft.remote_workspace=false",
            "global_disable.inherited_conversation.remote_workspace=false",
            "global_disable.new_conversation.remote_workspace=false",
        ]
    )


def run_admin_forced_scenario(fixture_state: dict, evidence: list[str]) -> None:
    host = fixture_state["host"]
    data = personalization_data(host)
    assert data.get(ENABLED) in (None, []), data
    assert data.get(DISABLED) in (None, []), data
    assert_category(host, None, False, "admin fresh draft default")

    set_global_categories(host, [CATEGORY], [])
    row = assert_category(host, None, False, "admin forced false")
    assert row.get("locked") is True, row
    assert row.get("locked_state") is False, row
    category = fixture.create_conversation(host)
    assert_category(host, category, False, "admin forced false conversation")
    response = host["direct"].request(
        "POST",
        "/api/tool-settings?workspace_id=default",
        {"category": CATEGORY, "enabled": True},
        headers={"X-CSRF-Token": host["csrf"]},
        expected=(403,),
    ).json()
    assert response.get("success") is False, response
    evidence.extend(
        [
            "admin_forced_false.personalization_enable=ignored",
            "admin_forced_false.tool_settings.locked=true",
            "admin_forced_false.tool_settings.locked_state=false",
            "admin_forced_false.new_conversation.remote_workspace=false",
            "admin_forced_false.tool_settings_enable=403",
        ]
    )


def run_acceptance(root: Path, binary: Path, evidence: Path | None) -> list[str]:
    provider = fixture.RemoteToolServer(("127.0.0.1", 0))
    thread = threading.Thread(target=provider.serve_forever, daemon=True)
    thread.start()
    fixtures: list[dict] = []
    try:
        main_fixture = start_fixture(
            root, binary, provider, label="Remote Default Tool Main"
        )
        fixtures.append(main_fixture)
        evidence_lines: list[str] = []
        run_main_scenario(main_fixture, evidence_lines)

        admin_fixture = start_fixture(
            root,
            binary,
            provider,
            label="Remote Default Tool Admin",
            policy={
                "global": {
                    "forced_category_states": {CATEGORY: False},
                }
            },
        )
        fixtures.append(admin_fixture)
        run_admin_forced_scenario(admin_fixture, evidence_lines)

        report = ["Remote workspace default tool Host HTTP: PASS"] + evidence_lines
        if evidence is not None:
            evidence.parent.mkdir(parents=True, exist_ok=True)
            evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
        return report
    finally:
        for item in fixtures:
            base.stop_process(item["process"], item["log"], item["label"])
        provider.shutdown()
        provider.server_close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, default=None)
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    binary = Path(
        os.environ.get(
            "ASTRION_HEADLESS_BIN",
            ROOT / "backend-rust" / "target" / "debug" / "astrion-headless",
        )
    ).resolve()
    assert binary.is_file() and os.access(binary, os.X_OK), binary
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-default-tool-", dir=TMP_ROOT))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    report: list[str] = []
    try:
        report = run_acceptance(root, binary, args.evidence)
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
