import AppKit
import CoreGraphics

// The part before the last occlusion is never sent through other apps. The
// intended endpoint must belong to the bound window, even for an instant move.
struct PointerPath {
    let from: CGPoint
    let to: CGPoint
    let motion: Int
    let dwell: Int

    init(_ args: Object) throws {
        guard let start = args["from"] as? Object,
              let x0 = start["x"] as? Double, let y0 = start["y"] as? Double,
              let x = args["x"] as? Double, let y = args["y"] as? Double,
              [x0, y0, x, y].allSatisfy({ $0.isFinite }),
              let ms = args["motion_ms"] as? Int, ms == 0 || ms == 175,
              let pause = args["hover_ms"] as? Int, (0...5000).contains(pause)
        else { throw Stop("invalid_hover_option") }
        from = CGPoint(x: x0, y: y0)
        to = CGPoint(x: x, y: y)
        motion = ms
        dwell = pause
    }

    var steps: Int { motion == 0 ? 1 : 12 }
    func point(_ i: Int) -> CGPoint {
        let t = Double(i) / Double(steps)
        return CGPoint(x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t)
    }
    func first(admitted: (CGPoint) -> Bool) throws -> Int {
        guard admitted(to) else { throw Stop("window_occluded") }
        var i = steps
        while i > 1 && admitted(point(i - 1)) { i -= 1 }
        return i
    }
    static func checkUser(_ current: CGPoint?, expected: CGPoint, pressed: Bool) throws {
        guard !pressed else { throw Stop("button_down") }
        guard let p = current, abs(p.x - expected.x) <= 0.75, abs(p.y - expected.y) <= 0.75
        else { throw Stop("pointer_changed") }
    }
}

func pointer(_ a: Object, _ app: NSRunningApplication, _ id: UInt32) throws -> Object {
    let path = try PointerPath(a)
    guard let real = a["real"] as? Bool, let bounds = a["bounds"] as? Object,
          let x = bounds["x"] as? Double, let y = bounds["y"] as? Double,
          let width = bounds["width"] as? Double, let height = bounds["height"] as? Double
    else { throw Stop("invalid_point") }
    let frame = CGRect(x: x, y: y, width: width, height: height)
    var expected = path.from
    func untouched() throws {
        if real {
            let pressed = [CGMouseButton.left, .right, .center].contains {
                CGEventSource.buttonState(.hidSystemState, button: $0)
            }
            try PointerPath.checkUser(CGEvent(source: nil)?.location, expected: expected, pressed: pressed)
        }
    }
    func current() throws {
        guard !app.isTerminated, instance(app) == a["instance"] as? String,
              let info = CGWindowListCopyWindowInfo(.optionIncludingWindow, id) as? [Object],
              let row = info.first, row["kCGWindowNumber"] as? UInt32 == id,
              row["kCGWindowOwnerPID"] as? Int32 == app.processIdentifier,
              let raw = row["kCGWindowBounds"] as? [String: NSNumber],
              CGRect(dictionaryRepresentation: raw as CFDictionary) == frame
        else { throw Stop("window_changed") }
    }
    func admitted(_ p: CGPoint) -> Bool { frame.contains(p) && (!real || hit(p, id)) }
    func wait(_ until: TimeInterval) throws {
        while true {
            try untouched()
            let left = until - ProcessInfo.processInfo.systemUptime
            if left <= 0 { return }
            Thread.sleep(forTimeInterval: min(left, 0.008))
        }
    }
    func notify(_ p: CGPoint) throws {
        if real {
            // Warping on its own generates no mouseMoved for AppKit tracking areas.
            guard let event = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved,
                                      mouseCursorPosition: p, mouseButton: .left)
            else { throw Stop("pointer_unavailable") }
            event.post(tap: .cghidEventTap)
        } else {
            guard let event = NSEvent.mouseEvent(with: .mouseMoved, location: .zero, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: Int(id), context: nil,
                eventNumber: 417, clickCount: 0, pressure: 0)?.cgEvent
            else { throw Stop("background_unavailable") }
            event.location = p
            event.postToPid(app.processIdentifier)
        }
    }
    try current()
    try untouched()
    let first = try path.first(admitted: admitted)
    send(["ready": true])
    guard readLine() == "next" else { throw Stop("cancelled") }
    let began = ProcessInfo.processInfo.systemUptime
    for i in first...path.steps {
        try wait(began + Double(path.motion * i) / Double(1000 * path.steps))
        let p = path.point(i)
        try current()
        guard admitted(p), admitted(path.to) else { throw Stop("window_occluded") }
        try untouched()
        if real {
            guard CGWarpMouseCursorPosition(p) == .success else { throw Stop("pointer_unavailable") }
            expected = p
        }
        try notify(p)
    }
    // The application may now create a tooltip or menu above the endpoint.
    // Never reposition or click to compensate for that change.
    let arrival = ProcessInfo.processInfo.systemUptime
    if real && path.dwell >= 15 {
        try wait(arrival + 0.015)
        try current()
        if admitted(path.to) { try untouched(); try notify(path.to) }
    }
    try wait(arrival + Double(path.dwell) / 1000)
    try current()
    try untouched()
    return ["arrived": true]
}
