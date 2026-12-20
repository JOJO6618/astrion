# macOS background context menus across displays still compete with foreground input

Local draft for a Cua discussion. No issue or PR has been submitted.

## Reproduction

I tested `cua-driver-rs-v0.76.3` at `c41cbc0c629bcf7eafea959a6ed4919b9717eecf` on macOS 15.6.1 arm64 with Word 16.100.1 and an AppKit `NSTextView` fixture. Each driver ran via `mcp --direct --embedded`. The foreground control was an independent key window with a mouse-down counter. The target occupied a dedicated 1920 × 1080 logical, 2×, non-mirrored virtual display.

1. Leave a separate application in front on the physical display. Select a known word in a disposable document. Confirm both the window identity and the selection rectangle.
2. Send `click` with `button=right`, `delivery_mode=background`, targeting screenshot pixels inside the selection. Repeat with the text area's element token.
3. In the stock driver both routes returned `context_menu_would_raise_window`, even when the two windows occupied disjoint displays. A source build without changes agreed on the AppKit fixture. `window_below_another_app` compares global z order without checking the displays.

## Measurements after a narrow experimental exception

For a single, explicitly nominated virtual display I tested a text-area-only exception while retaining the key-focus guard. With Word, the pixel route opened the native menu and the element route returned `element_disabled`. A fresh Cua snapshot exposed 20 menu items. Pressing the unique Font item opened Word's Font dialog, independently verified through AX and then cancelled.

I compared an unchanged focus guard to an experimental earlier release of the same focus claim. Both variants showed transient keyboard ownership by Word despite an unchanged foreground application and no key-window resignation notifications. The observed longest sampled excursions per trial ranged from 93.6 to 108.6 ms across five trials and 3.0 to 9.7 ms across six trials respectively. Sampling gaps and scheduling latency limit precision.

In seven trials with successful before-and-after controls, a system-routed synthetic left click at the stationary pointer over the foreground pad was counted five times. In those five cases the background menu closed. In the other two cases the menu remained usable and the pad did not count the click. One additional control failed before the right click and was excluded. This cannot establish the cause of every missed event. A PID-directed click to the same pad succeeded while the menu remained operable in both corresponding trials. Physical HID input remains untested.

## Proposed scope

Keep the existing refusal for production until the input-routing conflict is addressed. A useful regression test would check both system-routed click delivery and background menu survival, plus keyboard ownership during the action. Tracking the active app and final pointer location alone missed the transient effect here. A separate diagnostic could distinguish an overlapping window from a menu that may capture input across displays. Neither local experiment is ready to merge.
