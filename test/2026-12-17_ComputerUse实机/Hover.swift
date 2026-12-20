import Cocoa
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let w = NSWindow(contentRect: NSRect(x: 45,y: 65,width: 260,height: 130), styleMask: [.titled],backing: .buffered,defer: false)
w.title = "Astrion Hover Probe"
w.acceptsMouseMovedEvents = true
w.orderFrontRegardless()
var received = false
let old = CGEvent(source: nil)!.location
let monitor = NSEvent.addLocalMonitorForEvents(matching: .mouseMoved) { e in
    if e.window == w { received = true }
    return e
}
DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) {
    let point = CGPoint(x: w.frame.midX, y: NSScreen.screens[0].frame.height - w.frame.midY)
    let event = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: .left)!
    event.setIntegerValueField(.mouseEventWindowUnderMousePointer, value: Int64(w.windowNumber))
    event.setIntegerValueField(.mouseEventWindowUnderMousePointerThatCanHandleThisEvent, value: Int64(w.windowNumber))
    let addressed = NSEvent.mouseEvent(with: .mouseMoved, location: NSPoint(x: w.frame.width/2, y: w.frame.height/2), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 417, clickCount: 0, pressure: 0)!.cgEvent!
    addressed.location = point
    addressed.postToPid(getpid())
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.45) {
        print("received=\(received) unchanged=\(old == CGEvent(source: nil)!.location)")
        app.terminate(nil)
    }
}
app.run()
