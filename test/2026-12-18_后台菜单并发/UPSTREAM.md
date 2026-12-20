# macOS background menu focus and two pixel click paths

Local discussion draft for Cua Driver 0.76.3, commit `c41cbc0c629bcf7eafea959a6ed4919b9717eecf`. Reproduced on macOS 15.6.1 arm64. This report has not been filed upstream.

## Reproduction

Use a dedicated non-mirrored virtual display, a single background window and an independent foreground test application on the physical display. Use a blank input receiver in the foreground. Keep the pointer still. Run `cua-driver mcp --direct --embedded`, request background delivery, and keep a separate counter in the target app. Sample WindowServer key-focus ownership separately from frontmost application and pointer position. See [fixtures](Matrix.swift), [measurement](sample.py), [data](results.jsonl) and [build notes](REPRODUCE.md).

1. In a native toolbar, have a plain button call `NSMenu.popUp`. Compare an element press with a screenshot-coordinate left click on that same button. Repeat with a two-level menu. Read the menu before choosing a test item.
2. Compare a background pixel right click over an HTML button in Chrome with a page-defined context menu on the same page. The default Chrome menu opens a native popup. The page-defined handler prevents the default behavior and shows a DOM list.
3. Compare a conventional menu bar item press followed by a selection with invoking the full path directly. In separate trials post one controlled global left click only when two consecutive hit tests resolve to the blank foreground receiver. Record menu survival, receiver count and controls before and after the test.

## Findings

- `tools/click.rs` can issue a native hit-test `AXPress` before reaching the raw pixel path's key-focus guard. With the release binary, key focus was still away from the foreground test app at the pre-selection checkpoint after approximately 2.19 s for a toolbar menu and 2.72 s for a nested menu. The longest observed episodes through selection were 3.18 s and 3.48 s. Both calls reported `target_occluded` with `effect=refused`. Both menus actually opened, and both test commands subsequently ran once. An error after a real dispatch merits a state check before considering another click.
- A separate issue affects experiments that require a single active guard. A right click routed through `PixelActivationPolicy::SuppressTarget` arms an outer guard and another inside `with_focus_suppressed`. Instrumentation showed two registrations for the same action. Simply waiting longer did not help. Compare [before](trace-before.txt) and [after](trace-after.txt). Genuine overlapping actions must still be excluded from early release.
- With the same local toolchain and build profile, the unmodified and patched sources both executed all four synthetic commands. Their respective observed focus excursions in milliseconds were 88.51 / 2.92 for a pull-down, 84.94 / 3.34 for a segmented control, 80.65 / 3.30 for a toolbar menu and 71.02 / 5.34 for a nested menu. Each pair is one observation per build.
- Across builds, all 43 qualifying foreground clicks arrived and all 43 dismissed an open menu. The V5 candidate accounted for 18 of these. This is a synthetic HID-path test after menu opening. Physical-device contention at the focus transition remains untested. Color pickers can use layer 101 without exhibiting the same behavior.

## Candidate scope

[focus-v5.patch](focus-v5.patch) is a lab patch. It gates early release on a nominated isolated display, an active guard, unchanged foreground process, and actual key ownership by the target. It protects native hit-test presses and avoids redundant guard registration where the inner wrapper already covers the same action. It retains the original refusal policy. No diagnostic exceptions are part of this patch.

The 50 ms bounded settling period in the native hit-test path can increase call latency. One Word font sample reached 150 ms despite four subsequent short measurements. Process ownership checks and release are separate operations. A general implementation would need a trusted display ownership API, more concurrent-input testing and cross-version validation of private WindowServer APIs. Never enable the fixture-only exception in deployed builds.
