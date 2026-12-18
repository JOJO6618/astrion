import AppKit

// Only a fixed-location click on the blank part of our own already-key test pad.
// Refuse a changed front app, moving pointer, uncertain hit test, or unexpected window.
func require(_ ok: Bool) { if !ok { exit(2) } }
@_silgen_name("_AXUIElementGetWindow")
func windowNumber(_ element: AXUIElement, _ id: UnsafeMutablePointer<CGWindowID>) -> AXError
func attr(_ e: AXUIElement, _ k: String) -> CFTypeRef? {
    var v: CFTypeRef?
    AXUIElementCopyAttributeValue(e, k as CFString, &v)
    return v
}
_ = NSApplication.shared // NSWindow.windowNumber requires a live AppKit connection.
let a = CommandLine.arguments, controlID = UInt32(CommandLine.arguments[2])!
let pid = Int32(a[1])!, app = NSRunningApplication(processIdentifier: pid)
let root = AXUIElementCreateApplication(pid)
func guardWindow() -> AXUIElement {
    require(app?.bundleIdentifier == "org.astrion.test.MenuLab" && app?.isActive == true && app?.isTerminated == false)
    require(NSWorkspace.shared.frontmostApplication?.processIdentifier == pid)
    guard let wins = attr(root, "AXWindows") as? [AXUIElement], wins.count == 1,
          let w = wins.first, attr(w,"AXTitle") as? String == "MenuLab Control" else { exit(3) }
    var id: UInt32 = 0
    require(windowNumber(w, &id) == .success && id == controlID)
    return w
}
let panel = guardWindow(), desktop = CGDisplayBounds(CGMainDisplayID())
guard let point = CGEvent(source: nil)?.location else { exit(4) }
require(desktop.insetBy(dx: 12, dy: 60).contains(point))
if a[3] == "place" {
    var p = CGPoint(x: min(desktop.maxX - 352, max(0, point.x - 176)),
                    y: min(desktop.maxY - 200, max(38, point.y - 104)))
    require(AXUIElementSetAttributeValue(panel, "AXPosition" as CFString, AXValueCreate(.cgPoint, &p)!) == .success)
    exit(0)
}
require(a[3] == "click")
func checkPoint() {
    _ = guardWindow()
    require(NSEvent.pressedMouseButtons == 0 && CGEvent(source: nil)?.location == point)
    require(CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: .mouseMoved) > 1.0)
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],0) as? [[String:Any]] ?? []
    guard let row = list.first(where: { $0["kCGWindowNumber"] as? UInt32 == controlID && $0["kCGWindowOwnerPID"] as? Int32 == pid }),
          let bounds = row["kCGWindowBounds"] as? [String:Any], let rect = CGRect(dictionaryRepresentation:bounds as CFDictionary) else { exit(5) }
    require(rect.width == 352 && rect.height == 200 && rect.insetBy(dx: 8, dy: 12).contains(point) && point.y - rect.minY > 50)
    let here = NSPoint(x: point.x, y: desktop.height - point.y)
    require(NSWindow.windowNumber(at: here, belowWindowWithWindowNumber: 0) == Int(controlID))
}
checkPoint()
usleep(30000)
guard let down = CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: point, mouseButton: .left),
      let up = CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: point, mouseButton: .left) else { exit(6) }
down.flags = []; up.flags = []
checkPoint()
down.post(tap: .cghidEventTap)
up.post(tap: .cghidEventTap)
