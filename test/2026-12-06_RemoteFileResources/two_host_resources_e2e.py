"""Extend the real two-Host browser run with external assets on B only."""
from __future__ import annotations
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "2026-12-02_AstrionRemote"))
import two_host_knowledge_routing_e2e as fixture
import file_fixture

original = fixture.windows_browser_probe.verify


def verify(hosts, conversation, provider, browser_file, connect, tools, approvals):
    file_fixture.install(browser_file)
    # Blob URL must be built by an external script, not by a tool evaluation.
    script = browser_file.parent / "资源 assets" / "probe.js"
    with script.open("a") as output:
        output.write('addEventListener("DOMContentLoaded", () => { '
                     'document.querySelector("#remote-blob").href=URL.createObjectURL('
                     'new Blob(["Remote blob download\\n"],{type:"text/plain"})); });')
    evidence = original(hosts, conversation, provider, browser_file, connect, tools, approvals)
    opened = tools.wait_result(provider, "win_file_open", fixture.windows_browser_probe.PROBE)
    file_fixture.verify(opened)
    snapshots = [tools.wait_result(provider, call, fixture.windows_browser_probe.PROBE).get("snapshot", {}).get("text", "")
                 for call in ("win_file_open", "win_file_type", "win_data", "win_blob", "win_http")]
    # Action snapshots are incremental: the delayed update may have appeared in any earlier action.
    assert any("Delayed JS ready" in text for text in snapshots), snapshots
    return evidence + ["remote_external_js_css_import_image_and_modules=ok", "remote_delayed_external_script=ok"]


fixture.windows_browser_probe.verify = verify
if __name__ == "__main__":
    sys.exit(fixture.main())
