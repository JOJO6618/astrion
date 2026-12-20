import AppKit

// This process owns either the document or the foreground control, never both.
private func send(_ value: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: value) else { return }
    FileHandle.standardOutput.write(data + Data([10]))
}

private final class Editor: NSTextView {
    var context: NSMenu!
    override func menu(for event: NSEvent) -> NSMenu? { context }
}

private final class ClickPad: NSView {
    var delivered = 0
    override func mouseDown(with event: NSEvent) { delivered += 1 }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

private final class MenuLab: NSObject, NSApplicationDelegate, NSMenuDelegate {
    let sentinel = CommandLine.arguments[1] == "sentinel"
    let pid = ProcessInfo.processInfo.processIdentifier
    var window: NSWindow!
    let editor = Editor(frame: NSRect(x: 12, y: 12, width: 328, height: 148))
    let pad = ClickPad(frame: NSRect(x: 0, y: 0, width: 352, height: 172))
    let context = NSMenu(title: "FixtureContext")
    var opens = 0, closes = 0, commits = 0, gains = 0, losses = 0, deactivations = 0
    var opened = false, frontChanges = 0, mouseChanges = 0, samples = 0
    var initialFront: pid_t = 0
    var initialMouse = CGPoint.zero
    var previousFront: NSRunningApplication?
    var expectedFront: pid_t { NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1 }
    var mouse: CGPoint { CGEvent(source: nil)?.location ?? .zero }
    var screenID: UInt32 {
        (window.screen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value ?? 0
    }

    func applicationDidFinishLaunching(_ note: Notification) {
        let did = UInt32(CommandLine.arguments[2]) ?? 0
        guard let screen = NSScreen.screens.first(where: {
            ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value == (did == 0 ? CGMainDisplayID() : did)
        }) else { send(["error":"screen_missing"]); NSApp.terminate(nil); return }
        previousFront = NSWorkspace.shared.frontmostApplication
        let r = screen.visibleFrame
        let rect = NSRect(x: r.minX + 38, y: r.minY + 56, width: 352, height: 172)
        window = NSWindow(contentRect: rect, styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.title = sentinel ? "MenuLab Control" : "MenuLab Document"
        if sentinel {
            let title = NSTextField(labelWithString: "Astrion · Foreground test")
            title.frame = NSRect(x: 18, y: 128, width: 310, height: 28)
            pad.addSubview(title)
            window.contentView = pad
        } else {
            context.autoenablesItems = false
            context.delegate = self
            let item = context.addItem(withTitle: "MarkSelection417", action: #selector(commit), keyEquivalent: "")
            item.target = self
            editor.context = context
            editor.setAccessibilityLabel("MenuLabText417")
            editor.string = "Astrion MenuLab 417"
            editor.setSelectedRange(NSRange(location: 0, length: 7))
            window.contentView?.addSubview(editor)
            window.initialFirstResponder = editor
        }
        window.setFrameOrigin(rect.origin)
        window.orderBack(nil)
        window.displayIfNeeded()
        let center = NotificationCenter.default
        center.addObserver(forName: NSWindow.didBecomeKeyNotification, object: window, queue: nil) { [weak self] _ in self?.gains += 1 }
        center.addObserver(forName: NSWindow.didResignKeyNotification, object: window, queue: nil) { [weak self] _ in self?.losses += 1 }
        center.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: nil) { [weak self] _ in self?.deactivations += 1 }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: nil) { [weak self] n in
            guard let self, let a = n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication else { return }
            if a.processIdentifier != self.initialFront { self.frontChanges += 1 }
        }
        let poll = Timer(timeInterval: 0.003, repeats: true) { [weak self] _ in
            guard let self else { return }
            self.samples += 1
            if self.mouse != self.initialMouse { self.mouseChanges += 1 }
        }
        RunLoop.main.add(poll, forMode: .common)
        DispatchQueue.global(qos: .userInitiated).async {
            while let line = readLine() {
                RunLoop.main.perform(inModes: [.default, .eventTracking, .modalPanel]) { self.command(line) }
                CFRunLoopWakeUp(CFRunLoopGetMain())
            }
            RunLoop.main.perform(inModes: [.default, .eventTracking, .modalPanel]) { self.finish() }
            CFRunLoopWakeUp(CFRunLoopGetMain())
        }
        RunLoop.main.add(Timer(timeInterval: 95, repeats: false) { [weak self] _ in self?.finish() }, forMode: .common)
        reset()
        reply()
    }

    func reset() {
        gains = 0; losses = 0; deactivations = 0; frontChanges = 0; samples = 0
        initialMouse = mouse; initialFront = expectedFront; mouseChanges = 0; pad.delivered = 0
    }
    func command(_ line: String) {
        switch line {
        case "reset": reset()
        case "cancel": context.cancelTracking()
        case "ownFront" where sentinel:
            let current = NSWorkspace.shared.frontmostApplication
            guard ["com.astrion.desktop", "com.astrion.computeruse"].contains(current?.bundleIdentifier ?? ""),
                  NSEvent.pressedMouseButtons == 0,
                  CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: .keyDown) > 2 else {
                send(["error":"operator_busy"]); return
            }
            previousFront = current
            NSApp.activate(ignoringOtherApps: true)
            window.makeKeyAndOrderFront(nil)
        case "pulse" where sentinel:
            // Address our own test PID and exact window only. Never post global events.
            for type: NSEvent.EventType in [.leftMouseDown, .leftMouseUp] {
                let p = NSPoint(x: 50, y: 42)
                let event = NSEvent.mouseEvent(with: type, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, eventNumber: 417, clickCount: 1, pressure: 1)?.cgEvent
                let global = window.convertPoint(toScreen: p)
                event?.location = CGPoint(x: global.x, y: CGDisplayBounds(CGMainDisplayID()).height - global.y)
                event?.postToPid(pid)
            }
        case "quit": finish(); return
        default: break
        }
        reply()
    }
    func finish() {
        context.cancelTracking()
        if sentinel && expectedFront == pid, let prior = previousFront, !prior.isTerminated {
            _ = prior.activate(options: [])
        }
        NSApp.terminate(nil)
    }
    func menuWillOpen(_ menu: NSMenu) {
        opened = true; opens += 1
        let generation = opens
        RunLoop.main.add(Timer(timeInterval: 2.5, repeats: false) { [weak self] _ in
            if let s = self, s.opens == generation && s.opened { s.context.cancelTracking() }
        }, forMode: .common)
    }
    func menuDidClose(_ menu: NSMenu) { opened = false; closes += 1 }
    @objc func commit() { commits += 1 }
    func reply() {
        let state: [String: Any] = ["pid":pid, "window":window.windowNumber, "screen":screenID,
             "key":window.isKeyWindow, "front":expectedFront == pid, "sameFront":expectedFront == initialFront,
             "gains":gains, "losses":losses, "deactivations":deactivations, "frontChanges":frontChanges,
             "opens":opens, "closes":closes, "open":opened, "commits":commits, "pulse":pad.delivered,
             "pointerMoved":mouseChanges > 0, "samples":samples, "scale":window.backingScaleFactor,
             "selected":editor.selectedRange().length, "height":window.frame.height]
        send(state)
    }
}

let application = NSApplication.shared
application.setActivationPolicy(.accessory)
private let lab = MenuLab()
application.delegate = lab
application.run()
