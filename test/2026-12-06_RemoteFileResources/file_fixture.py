"""Local assets for the existing two-Host production browser fixture."""
from pathlib import Path


def install(page: Path) -> None:
    assets = page.parent / "资源 assets"
    (assets / "nested").mkdir(parents=True)
    (assets / "probe.js").write_text(
        "document.querySelector('#external-js').textContent='External JS ready';"
        "setTimeout(() => { const s=document.createElement('script');"
        "s.src='资源 assets/nested/delayed.js'; document.head.append(s); }, 4500);"
    )
    (assets / "nested" / "delayed.js").write_text(
        "document.querySelector('#delayed-js').textContent='Delayed JS ready';"
    )
    (assets / "module.js").write_text(
        "import { value } from './nested/value.js';"
        "document.querySelector('#module-js').textContent=value;"
    )
    (assets / "nested" / "value.js").write_text("export const value='Module import ready';")
    (assets / "style.css").write_text("@import './nested/import.css'; #external-css { color: rgb(12, 34, 56) }")
    (assets / "nested" / "import.css").write_text(
        "#external-css { background-image: url('./pixel.svg'); border-top-width: 7px; border-top-style: solid }")
    (assets / "nested" / "pixel.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><path fill="red" d="M0 0h1v1H0z"/></svg>')
    with page.open("a") as output:
        output.write(
            '<p id="external-js">JS pending</p><p id="module-js">Module pending</p>'
            '<p id="delayed-js">Delayed pending</p><p id="external-css">CSS pending</p>'
            '<link rel="stylesheet" href="资源 assets/style.css?fixture=1">'
            '<script src="资源 assets/probe.js?fixture=1"></script>'
            '<script type="module" src="资源 assets/module.js"></script>'
            '<script>addEventListener("load", () => { const s=getComputedStyle(document.querySelector("#external-css"));'
            'document.querySelector("#external-css").textContent = s.color === "rgb(12, 34, 56)" && s.borderTopWidth === "7px" ? "External CSS import ready" : "CSS failed"; });</script>'
        )


def verify(result: dict) -> None:
    snapshot = result["snapshot"]["text"]
    for text in ("External JS ready", "External CSS import ready", "Module import ready"):
        assert text in snapshot, result
