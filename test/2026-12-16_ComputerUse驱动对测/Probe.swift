import AppKit
import Foundation

// A real background AppKit window. Replies come from the target, not the driver.
// Only report whether the editable field equals the fixture's expected input.
final class Probe: NSObject, NSApplicationDelegate {
    private var window: NSWindow!
    private let field = NSTextField(frame: NSRect(x: 20, y: 84, width: 310, height: 28))
    private let countLabel = NSTextField(labelWithString: "Count 0")
    private let button = NSButton(title: "Increment", target: nil, action: nil)
    private let toggle = NSButton(checkboxWithTitle: "Flag", target: nil, action: nil)
    private let patch = NSView(frame: NSRect(x: 270, y: 122, width: 60, height: 54))
    private var count = 0 {
        didSet {
            patch.layer?.backgroundColor = (count.isMultiple(of: 2) ? NSColor.blue : NSColor.red).cgColor
        }
    }
    private var activations = 0
    private var keyEvents = 0
    private var workspaceActivations = 0
    private var frontSamples = 0
    private var samples = 0
    private var previousApp: pid_t = -1

    private var isFront: Bool {
        NSWorkspace.shared.frontmostApplication?.processIdentifier == ProcessInfo.processInfo.processIdentifier
    }
    private let expected = "星河 Astrion 42"

    func applicationDidFinishLaunching(_ notification: Notification) {
        window = NSWindow(contentRect: NSRect(x: 40, y: 60, width: 360, height: 190),
                          styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.title = "AstrionBenchTarget"
        window.isReleasedWhenClosed = false
        field.placeholderString = "ProbeText"
        field.setAccessibilityLabel("ProbeText")
        field.identifier = NSUserInterfaceItemIdentifier("ProbeText")
        countLabel.frame = NSRect(x: 22, y: 132, width: 245, height: 24)
        button.frame = NSRect(x: 15, y: 22, width: 143, height: 36)
        button.target = self
        button.action = #selector(increment)
        toggle.frame = NSRect(x: 180, y: 28, width: 110, height: 22)
        patch.wantsLayer = true
        patch.layer?.backgroundColor = NSColor.blue.cgColor
        for view in [countLabel, field, button, toggle, patch] as [NSView] {
            window.contentView!.addSubview(view)
        }
        window.initialFirstResponder = field
        NotificationCenter.default.addObserver(forName: NSWindow.didBecomeKeyNotification, object: window,
                                                queue: .main) { [weak self] _ in self?.keyEvents += 1 }
        // AX can change NSApp.isActive without changing the actual front application.
        // Listen to the workspace independently. Do not record another app's identity.
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification,
            object: nil, queue: .main) { [weak self] note in
            if let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication,
               app.processIdentifier == ProcessInfo.processInfo.processIdentifier {
                self?.workspaceActivations += 1
            }
        }
        Timer.scheduledTimer(withTimeInterval: 0.01, repeats: true) { [weak self] _ in
            guard let self else { return }
            self.samples += 1
            if self.isFront { self.frontSamples += 1 }
        }
        window.orderBack(nil)
        window.displayIfNeeded()
        previousApp = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
        reply()
        DispatchQueue.global().async {
            while let command = readLine() {
                DispatchQueue.main.async { self.control(command) }
            }
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 110) { NSApp.terminate(nil) }
    }

    func applicationDidBecomeActive(_ notification: Notification) { activations += 1 }
    @objc private func increment() {
        count += 1
        countLabel.stringValue = "Count \(count)"
    }

    private func control(_ command: String) {
        switch command {
        case "quit": NSApp.terminate(nil); return
        case "reset":
            field.stringValue = ""
            toggle.state = .off
            count = 0
            countLabel.stringValue = "Count 0"
            button.title = "Increment"
            button.isEnabled = true
            activations = 0
            keyEvents = 0
            workspaceActivations = 0
            frontSamples = 0
            samples = 0
            previousApp = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
        case "disable": button.isEnabled = false
        case "increment": increment()
        case "rename": button.title = "Other action"
        case "restore": button.title = "Increment"; button.isEnabled = true
        case "state": break
        default: return
        }
        window.displayIfNeeded()
        reply()
    }

    private func reply() {
        let text = field.currentEditor()?.string ?? field.stringValue
        let result: [String: Any] = [
            "pid": ProcessInfo.processInfo.processIdentifier, "window": window.windowNumber,
            "visible": window.isVisible, "active": NSApp.isActive, "activations": activations,
            "keyEvents": keyEvents, "key": window.isKeyWindow, "count": count,
            "workspaceActivations": workspaceActivations, "frontSamples": frontSamples,
            "samples": samples, "isFront": isFront,
            "frontUnchanged": NSWorkspace.shared.frontmostApplication?.processIdentifier == previousApp,
            "textMatches": text == expected, "empty": text.isEmpty, "checked": toggle.state == .on,
            "button": button.title, "enabled": button.isEnabled
        ]
        let data = try! JSONSerialization.data(withJSONObject: result)
        FileHandle.standardOutput.write(data + Data([10]))
    }
}
let app = NSApplication.shared
let delegate = Probe()
app.setActivationPolicy(.accessory)
app.delegate = delegate
app.run()
