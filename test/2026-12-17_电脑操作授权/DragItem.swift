import AppKit
import Foundation

// Compile alongside the production PermissionPanel.swift without the host's
// process entry point. Nothing in this test opens System Settings.
struct Stop: Error { init(_ code: String) {} }
func send(_ value: [String: Any]) { fatalError("no IPC in a drag test") }
func decode(_ line: String) throws -> [String: Any] { throw Stop("no IPC") }

@main struct DragItemTest {
    @MainActor static func main() throws {
        NSApplication.shared.setActivationPolicy(.prohibited)
        let file = URL(fileURLWithPath: CommandLine.arguments[1]).resolvingSymlinksInPath()
        guard Bundle(url: file)?.bundleIdentifier == "com.astrion.computeruse" else { exit(1) }
        let frame = NSRect(x: 12, y: 63, width: 240, height: 92)
        let view = ApplicationDragView(application: file, frame: frame)
        let container = NSView(frame: NSRect(x: 0, y: 0, width: 264, height: 166))
        container.addSubview(view)
        // The icon and its label should both start the native file drag.
        precondition(container.hitTest(NSPoint(x: frame.midX, y: frame.minY+54)) === view)
        precondition(container.hitTest(NSPoint(x: frame.midX, y: frame.minY+9)) === view)
        let item = view.applicationItem()
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        guard let writer = item.item as? NSPasteboardWriting,
              board.writeObjects([writer]), board.types?.contains(.fileURL) == true,
              let files = board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL],
              files.count == 1, files[0].resolvingSymlinksInPath().path == file.path
        else { print("wrong drag item"); exit(2) }
        print("icon and label drag one public.file-url", file.lastPathComponent)
    }
}
