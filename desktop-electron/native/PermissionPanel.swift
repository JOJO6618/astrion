import AppKit
import Foundation

// This is a native file drag, with the same public.file-url representation as
// dragging the running .app from Finder. The renderer never supplies a path.
@MainActor
final class ApplicationDragView: NSView, NSDraggingSource {
    let url: URL
    private let icon: NSImage
    private var downPoint: NSPoint?

    init(application: URL, frame: NSRect) {
        url = application
        icon = NSWorkspace.shared.icon(forFile: application.path)
        icon.size = NSSize(width: 64, height: 64)
        super.init(frame: frame)
        let image = NSImageView(frame: iconFrame)
        image.image = icon
        image.imageScaling = .scaleProportionallyUpOrDown
        addSubview(image)
        let name = application.deletingPathExtension().lastPathComponent
        let label = NSTextField(labelWithString: name)
        label.frame = NSRect(x: 4, y: 0, width: bounds.width - 8, height: 20)
        label.alignment = .center
        label.font = .systemFont(ofSize: 14, weight: .semibold)
        label.lineBreakMode = .byTruncatingMiddle
        addSubview(label)
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel(name)
    }
    required init?(coder: NSCoder) { nil }
    private var iconFrame: NSRect { NSRect(x: bounds.midX - 32, y: 25, width: 64, height: 64) }
    override func hitTest(_ point: NSPoint) -> NSView? { frame.contains(point) ? self : nil }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .openHand) }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { downPoint = event.locationInWindow }
    override func mouseUp(with event: NSEvent) { downPoint = nil }
    override func mouseDragged(with event: NSEvent) {
        let p = event.locationInWindow
        guard let origin = downPoint, hypot(p.x - origin.x, p.y - origin.y) >= 3 else { return }
        downPoint = nil
        beginDraggingSession(with: [applicationItem()], event: event, source: self)
    }
    func applicationItem() -> NSDraggingItem {
        let item = NSDraggingItem(pasteboardWriter: url as NSURL)
        item.setDraggingFrame(iconFrame, contents: icon)
        return item
    }
    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        context == .outsideApplication ? [.copy, .link, .generic] : []
    }
}

@MainActor
private final class PermissionPanel: NSPanel {
    override func close() {
        super.close()
        NSApp.terminate(nil)
    }
    override func cancelOperation(_ sender: Any?) { close() }
}

private enum PanelError: Error { case invalidApplication, invalidOptions }

@main
@MainActor
struct PermissionPanelHost {
    static func main() throws { try runPermissionPanel() }
}

@MainActor
private func runPermissionPanel() throws {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    guard let input = readLine(),
          let parent = NSRunningApplication(processIdentifier: getppid()),
          let application = parent.bundleURL?.resolvingSymlinksInPath(),
          application.pathExtension == "app",
          let executable = Bundle(url: application)?.executableURL,
          executable.resolvingSymlinksInPath() == parent.executableURL?.resolvingSymlinksInPath()
    else { throw PanelError.invalidApplication }
    guard let options = try JSONSerialization.jsonObject(with: Data(input.utf8)) as? [String: String],
          let title = options["title"], let hint = options["instruction"],
          let screen = NSScreen.screens.first(where: { $0.frame.contains(NSEvent.mouseLocation) }) ?? NSScreen.main
    else { throw PanelError.invalidOptions }
    let panel = PermissionPanel(contentRect: NSRect(x: 0, y: 0, width: 264, height: 166),
                                styleMask: [.titled, .closable, .nonactivatingPanel],
                                backing: .buffered, defer: false)
    panel.title = title
    panel.appearance = NSAppearance(named: options["theme"] == "dark" ? .darkAqua : .aqua)
    panel.level = .floating
    panel.hidesOnDeactivate = false
    panel.isReleasedWhenClosed = false
    panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
    panel.isMovableByWindowBackground = false
    let drag = ApplicationDragView(application: application, frame: NSRect(x: 12, y: 63, width: 240, height: 92))
    let instruction = NSTextField(wrappingLabelWithString: hint)
    instruction.font = .systemFont(ofSize: 13)
    instruction.textColor = .secondaryLabelColor
    instruction.alignment = .center
    instruction.frame = NSRect(x: 16, y: 5, width: 232, height: 50)
    panel.contentView?.addSubview(drag)
    panel.contentView?.addSubview(instruction)
    let area = screen.visibleFrame
    panel.setFrameOrigin(NSPoint(x: area.minX + 18, y: max(area.minY, area.midY - panel.frame.height / 2)))
    // Stay beside System Settings without taking keyboard focus from it.
    panel.orderFrontRegardless()
    let result: [String: Any] = ["ready": panel.isVisible, "application": application.path]
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: result) + Data([10]))
    DispatchQueue.global().async {
        while readLine() != nil {}
        DispatchQueue.main.async { NSApp.terminate(nil) }
    }
    withExtendedLifetime(panel) { app.run() }
}
