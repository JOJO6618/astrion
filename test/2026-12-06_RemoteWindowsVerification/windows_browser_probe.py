"""Exercise remote file-page approvals and three downloads through both Hosts."""
from __future__ import annotations

import re
import time

PROBE = "REMOTE_WINDOWS_FILE_DOWNLOAD_PROBE"
FILES = {
    "data": ("remote-data.txt", "Remote data download\n"),
    "blob": ("remote-blob.txt", "Remote blob download\n"),
    "http": ("remote-http.txt", "Remote HTTP download\n"),
}


def respond(model, results) -> None:
    if "win_file_open" not in results:
        model.tool_call("browser_navigate", {"url": model.server.browser_file_url}, "win_file_open")
        return
    actions = [
        ("win_file_type", "browser_type", "Target file input", {"text": "Remote input verified"}),
        ("win_data", "browser_click", "Download remote data", {}),
        ("win_blob", "browser_click", "Download remote blob", {}),
        ("win_http", "browser_click", "Download remote HTTP", {}),
    ]
    for call, tool, label, extra in actions:
        if call not in results:
            snapshot = results["win_file_open"]["snapshot"]["text"]
            ref = re.search(re.escape(label) + r'[^\n]*\[ref=(e\d+)\]', snapshot).group(1)
            model.tool_call(tool, {"target": ref, "element": label, **extra}, call)
            return
    if "win_downloads" not in results:
        model.tool_call("browser_downloads", {}, "win_downloads")
    else:
        model.answer("remote file input and downloads observed")


def verify(hosts, conversation, provider, browser_file, connect, fixture, approvals) -> list[str]:
    origin = provider.browser_url.removesuffix("/fixture")
    with browser_file.open("a", encoding="utf-8") as page:
        page.write(
            '<label>Target file input <input aria-label="Target file input"></label>'
            '<a download="remote-data.txt" href="data:text/plain,Remote%20data%20download%0A">Download remote data</a>'
            '<a id="remote-blob" download="remote-blob.txt">Download remote blob</a>'
            f'<a download="remote-http.txt" href="{origin}/download">Download remote HTTP</a>'
            '<script>document.querySelector("#remote-blob").href = URL.createObjectURL('
            'new Blob(["Remote blob download\\n"], {type:"text/plain"}));</script>'
        )
    host = hosts["a"]
    task = connect.start_probe(host, conversation, PROBE)
    for call, tool in (("win_file_type", "browser_type"), ("win_data", "browser_click"),
                       ("win_blob", "browser_click"), ("win_http", "browser_click")):
        approval = approvals.wait_tool_approval(host, provider, conversation, call, tool, PROBE, timeout=65)
        assert approval["preview"]["browser_url"] == provider.browser_file_url, approval
        approvals.decide_approval(host, approval, "approved")
    assert connect.wait_task(host, task, timeout=180)["status"] == "succeeded"
    typed = fixture.wait_result(provider, "win_file_type", PROBE)
    assert typed["success"] is True and "Remote input verified" in typed["snapshot"]["text"], typed
    for kind, (name, expected) in FILES.items():
        result = fixture.wait_result(provider, f"win_{kind}", PROBE)
        assert result["success"] is True, result
        target = hosts["b"]["workspace"] / ".astrion" / "browser_downloads" / name
        deadline = time.monotonic() + 15
        while not target.is_file() and time.monotonic() < deadline:
            time.sleep(0.1)
        assert target.read_bytes() == expected.encode(), (kind, target)
        assert not (host["workspace"] / ".astrion" / "browser_downloads" / name).exists()
    downloads = fixture.wait_result(provider, "win_downloads", PROBE)
    assert downloads["success"] is True, downloads
    records = downloads.get("downloads", [])
    for name, expected in FILES.values():
        record = next(item for item in records if item.get("name") == name)
        assert record["state"] == "completed", record
        assert record["received"] == len(expected.encode()), record
    return ["remote_file_page_input_approval=ok", "remote_data_blob_http_downloads_b_only=ok"]
