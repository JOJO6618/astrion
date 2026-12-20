import AppKit
import Foundation

// Inspect only display metadata. No windows, AX lookups, input or capture.
struct ModeError: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

func displayID(_ screen: NSScreen) -> CGDirectDisplayID? {
    (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
}

func screenIDs() -> [CGDirectDisplayID] {
    NSScreen.screens.compactMap(displayID).sorted()
}

func waitUntil(_ ready: () -> Bool) -> Bool {
    for _ in 0..<50 {
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.05))
        if ready() { return true }
    }
    return false
}

func checkMode(_ width: Int, _ height: Int, _ scale: Int, _ original: [CGDirectDisplayID]) throws {
    guard screenIDs() == original else { throw ModeError("Display layout changed before test") }
    let process = Process()
    let input = Pipe()
    let output = Pipe()
    let serial = UInt32.random(in: 1...0x7fffffff)
    process.executableURL = URL(fileURLWithPath: "desktop-electron/dist-rust/mac-arm64/Astrion.app/Contents/Resources/computer-use/display")
    process.arguments = [String(width), String(height), String(scale), String(serial), "Astrion Display Test"]
    process.standardInput = input
    process.standardOutput = output
    try process.run()
    defer {
        input.fileHandleForWriting.closeFile()
        if !waitUntil({ !process.isRunning }) && process.isRunning { process.terminate() }
        process.waitUntilExit()
    }
    let reply = output.fileHandleForReading.availableData
    guard !reply.isEmpty,
          let info = try JSONSerialization.jsonObject(with: reply) as? [String: NSNumber],
          let id = info["id"]?.uint32Value, !original.contains(id),
          waitUntil({ screenIDs() == (original + [id]).sorted() }),
          let screen = NSScreen.screens.first(where: { displayID($0) == id }),
          let mode = CGDisplayCopyDisplayMode(id), CGDisplaySerialNumber(id) == serial,
          CGDisplayIsInMirrorSet(id) == 0, CGDisplayIsOnline(id) != 0,
          CGMainDisplayID() == original[0] else { throw ModeError("Unable to verify the test display") }
    print("\(width)x\(height) @\(scale)x -> \(mode.width)x\(mode.height), \(mode.pixelWidth)x\(mode.pixelHeight) px, backing=\(screen.backingScaleFactor)")
    guard mode.width == width, mode.height == height,
          mode.pixelWidth == width * scale, mode.pixelHeight == height * scale,
          screen.backingScaleFactor == CGFloat(scale) else { throw ModeError("Mode mismatch") }
}

NSApplication.shared.setActivationPolicy(.prohibited)
let baseline = screenIDs()
guard baseline.count == 1, CGDisplayIsBuiltin(baseline[0]) != 0 else {
    throw ModeError("Run on a test Mac with only its built-in display")
}
for (width, height) in [(1280, 800), (1440, 900), (1920, 1080)] {
    for scale in [1, 2] {
        try checkMode(width, height, scale, baseline)
        guard waitUntil({ screenIDs() == baseline }) else { throw ModeError("Display did not detach") }
    }
}
print("All six modes verified. Restored original displays \(screenIDs())")
