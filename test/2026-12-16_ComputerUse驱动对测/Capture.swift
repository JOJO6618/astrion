import AppKit
import CoreMedia
import CoreVideo
import ScreenCaptureKit

// Report changes of the red/blue validation patch. Never persist a frame.
private func emit(_ fields: [String: Any]) {
    let data = try! JSONSerialization.data(withJSONObject: fields)
    FileHandle.standardOutput.write(data + Data([10]))
}

private func color(red: UInt8, blue: UInt8) -> String {
    if Int(red) - Int(blue) > 120 { return "red" }
    if Int(blue) - Int(red) > 120 { return "blue" }
    return "unknown"
}

private final class Sink: NSObject, SCStreamOutput {
    private var last = ""
    func stream(_ stream: SCStream, didOutputSampleBuffer frame: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, let image = frame.imageBuffer else { return }
        CVPixelBufferLockBaseAddress(image, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        guard let ptr = CVPixelBufferGetBaseAddress(image) else { return }
        let x = CVPixelBufferGetWidth(image) * 5 / 6
        let y = CVPixelBufferGetHeight(image) * 31 / 100
        let p = ptr.advanced(by: y * CVPixelBufferGetBytesPerRow(image) + 4 * x).assumingMemoryBound(to: UInt8.self)
        let value = color(red: p[2], blue: p[0])
        if value != last && value != "unknown" {
            emit(["patch": value])
            last = value
        }
    }
}

@main struct Capture {
    static func main() async throws {
        let args = CommandLine.arguments
        if args.count == 2 && args[1] == "decode" {
            let bytes = FileHandle.standardInput.readDataToEndOfFile()
            guard let bmp = NSBitmapImageRep(data: bytes),
                  let sample = bmp.colorAt(x: bmp.pixelsWide * 5 / 6, y: bmp.pixelsHigh * 31 / 100)?.usingColorSpace(.sRGB)
            else { emit(["patch": "invalid"]); return }
            let value = color(red: UInt8(clamping: Int(255 * sample.redComponent)),
                              blue: UInt8(clamping: Int(255 * sample.blueComponent)))
            emit(["patch": value, "width": bmp.pixelsWide, "height": bmp.pixelsHigh])
            return
        }
        // Connect to WindowServer first, just as in native/quick-capture.swift.
        NSApplication.shared.setActivationPolicy(.prohibited)
        _ = NSScreen.screens
        guard args.count == 4, let pid = Int32(args[1]), let id = UInt32(args[2]),
              let fps = Int32(args[3]), [15, 30].contains(fps), CGPreflightScreenCaptureAccess()
        else { emit(["error": "invalid input or capture permission missing"]); return }
        let all = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let match = all.windows.first(where: {
            $0.windowID == id && $0.owningApplication?.processID == pid &&
            $0.owningApplication?.bundleIdentifier == "org.astrion.test.DriverComparison"
        }) else { emit(["error": "fixture not found"]); return }
        let filter = SCContentFilter(desktopIndependentWindow: match)
        let options = SCStreamConfiguration()
        options.capturesAudio = false
        options.showsCursor = false
        options.ignoreShadowsSingleWindow = true
        options.width = Int(filter.contentRect.width)
        options.height = Int(filter.contentRect.height)
        options.pixelFormat = kCVPixelFormatType_32BGRA
        options.minimumFrameInterval = CMTime(value: 1, timescale: fps)
        let stream = SCStream(filter: filter, configuration: options, delegate: nil)
        let sink = Sink()
        try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: DispatchQueue(label: "fixture.frames"))
        try await stream.startCapture()
        _ = await Task.detached { readLine() }.value
        try await stream.stopCapture()
    }
}
