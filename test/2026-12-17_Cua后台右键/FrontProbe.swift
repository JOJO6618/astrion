import AppKit

// A second process observes WindowServer and delivers test input only to MenuLab Control.
// No keyboard capture, no global event taps, no window titles in the output.
func emit(_ payload: [String: Any]) {
    if let data = try? JSONSerialization.data(withJSONObject: payload) {
        FileHandle.standardOutput.write(data + Data([10]))
    }
}

let a = CommandLine.arguments
let pid = Int32(a[1])!, wid = Int(a[2])!, target = Int32(a[3])!, tid = Int(a[4])!
let sent = NSRunningApplication(processIdentifier: pid)
let app = NSRunningApplication(processIdentifier: target)
let testID = "org.astrion.test.MenuLab"
let wordID = "com.microsoft.Word"
func windows() -> [[String: Any]] {
    CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], 0) as? [[String: Any]] ?? []
}
func matches(_ w: [String: Any], _ owner: Int32, _ id: Int) -> Bool {
    w["kCGWindowOwnerPID"] as? Int32 == owner && w["kCGWindowNumber"] as? Int == id
}
func frame(_ w: [String: Any]) -> CGRect? {
    guard let b = w["kCGWindowBounds"] as? [String: Any] else { return nil }
    return CGRect(dictionaryRepresentation: b as CFDictionary)
}
let initial = windows()
guard sent?.bundleIdentifier == testID, [testID, wordID].contains(app?.bundleIdentifier ?? ""),
      let control = initial.first(where: { matches($0, pid, wid) }),
      control["kCGWindowName"] as? String == "MenuLab Control", let rect = frame(control),
      let doc = initial.first(where: { matches($0, target, tid) }), let bounds = frame(doc) else {
    emit(["error":"identity"]); exit(1)
}
let setLocal = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGEventSetWindowLocation").map {
    unsafeBitCast($0, to: (@convention(c) (CGEvent, Double, Double) -> Void).self)
}
func pulse() -> Bool {
    guard sent?.isTerminated == false, sent?.isActive == true, NSEvent.pressedMouseButtons == 0,
          let current = windows().first(where: { matches($0, pid, wid) }), frame(current) == rect else { return false }
    let loc = CGPoint(x: 62, y: 100)
    let screen = CGPoint(x: rect.minX + loc.x, y: rect.minY + loc.y)
    for kind: NSEvent.EventType in [.leftMouseDown, .leftMouseUp] {
        guard let ns = NSEvent.mouseEvent(with: kind, location: NSPoint(x: loc.x, y: rect.height - loc.y),
          modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: wid,
          context: nil, eventNumber: 0, clickCount: 1, pressure: kind == .leftMouseDown ? 1 : 0),
          let event = ns.cgEvent else { return false }
        event.location = screen
        setLocal?(event, loc.x, loc.y)
        event.setIntegerValueField(.mouseEventWindowUnderMousePointer, value: Int64(wid))
        event.setIntegerValueField(.mouseEventWindowUnderMousePointerThatCanHandleThisEvent, value: Int64(wid))
        event.postToPid(pid)
    }
    return true
}
var samples = 0, raised = 0, overlap = 0, missing = 0, menus = 0, events = 0
var menu = false
func sample() {
    let list = windows()
    samples += 1
    guard let f = list.firstIndex(where: { matches($0, pid, wid) }),
          let t = list.firstIndex(where: { matches($0, target, tid) }) else { missing += 1; return }
    if t < f { raised += 1; if rect.intersects(bounds) { overlap += 1 } }
    menu = list.contains { row in
        guard row["kCGWindowOwnerPID"] as? Int32 == target, let layer = row["kCGWindowLayer"] as? Int,
              layer >= 100, let r = frame(row), r.width > 10, r.height > 10 else { return false }
        return true
    }
    if menu { menus += 1 }
}
func status() {
    sample()
    emit(["samples":samples,"above":raised,"overlap":overlap,"missing":missing,"menuFrames":menus,
          "menu":menu,"events":events,"separated":!rect.intersects(bounds),"local":setLocal != nil])
}
status()
let timer = Timer(timeInterval: 0.008, repeats: true) { _ in sample() }
RunLoop.main.add(timer, forMode: .common)
DispatchQueue.global().async {
    while let line = readLine() {
        DispatchQueue.main.async {
            if line == "reset" { samples = 0; raised = 0; overlap = 0; missing = 0; menus = 0; events = 0 }
            if line == "pulse", pulse() { events += 1 }
            if line == "quit" { exit(0) }
            status()
        }
    }
    exit(0)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 90) { exit(0) }
RunLoop.main.run()
