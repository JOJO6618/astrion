import AppKit
import ScreenCaptureKit
import Vision

private final class Frames: NSObject, SCStreamOutput, SCStreamDelegate {
    let context = CIContext(options:[.cacheIntermediates:false])
    let queue = DispatchQueue(label: "astrion.computer.frames")
    let alpha: Bool
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    init(alpha: Bool) { self.alpha = alpha }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        queue.async {
            send(["error": "stream_stopped_\((error as NSError).code)"])
            exit(1)
        }
    }
    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        autoreleasepool {
            guard sample.isValid, let buffer = sample.imageBuffer else { return }
            if let rows = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false)
                as? [[SCStreamFrameInfo: Any]], let raw = rows.first?[.status] as? Int,
                raw != SCFrameStatus.complete.rawValue { return }
            let image = CIImage(cvPixelBuffer:buffer)
            // Preserve the actual window outline. An entire display is opaque.
            let encoded = alpha
                ? context.pngRepresentation(of: image, format: .RGBA8, colorSpace: space)
                : context.jpegRepresentation(of: image, colorSpace: space, options: [:])
            guard let data = encoded else { return }
            send(["frame":data.base64EncodedString()])
        }
    }
}
// Verify the window server's visible owners independently of ScreenCaptureKit.
// Discard a still if a protected process appeared while the filter was built.
private func checkDisplayOwners(_ id: CGDirectDisplayID, excluded: Set<pid_t>) throws {
    guard let rows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
        kCGNullWindowID) as? [Object] else { throw Stop("capture_unavailable") }
    let display = CGDisplayBounds(id)
    var checked = excluded
    for row in rows {
        guard let pid = row["kCGWindowOwnerPID"] as? Int32, pid > 1,
              let bounds = row["kCGWindowBounds"] as? [String: NSNumber],
              let rect = CGRect(dictionaryRepresentation: bounds as CFDictionary),
              rect.intersects(display), checked.insert(pid).inserted else { continue }
        if AstrionIdentity.protected(pid: pid) { throw Stop("capture_unavailable") }
    }
}

@MainActor func capture(_ a: Object, stream: Bool) async throws {
    guard #available(macOS 14.0, *), CGPreflightScreenCaptureAccess() else { throw Stop("screen_recording_required") }
    let all = try await SCShareableContent.excludingDesktopWindows(false,onScreenWindowsOnly:false)
    let filter: SCContentFilter
    var excludedPIDs = Set<pid_t>()
    if let did = a["screen"] as? UInt32 {
        guard let d = all.displays.first(where:{$0.displayID == did}),
              let uuid = CGDisplayCreateUUIDFromDisplayID(did), CFUUIDCreateString(nil,uuid.takeRetainedValue()) as String == a["uuid"] as? String else { throw Stop("display_changed") }
        // Exclude processes before the first frame, including future windows
        // of the same application. Neither the encoder nor OCR sees them.
        var excluded = [pid_t: SCRunningApplication]()
        for app in all.applications + all.windows.compactMap(\.owningApplication) {
            if AstrionIdentity.protected(pid: app.processID) {
                excluded[app.processID] = app
            }
        }
        excludedPIDs = Set(excluded.keys)
        try checkDisplayOwners(did, excluded: excludedPIDs)
        filter = SCContentFilter(display: d, excludingApplications: Array(excluded.values), exceptingWindows: [])
    } else {
        let app = try application(a)
        guard let w = all.windows.first(where:{ $0.windowID == a["id"] as? UInt32 && $0.owningApplication?.processID == app.processIdentifier }) else { throw Stop("window_changed") }
        filter = SCContentFilter(desktopIndependentWindow:w)
    }
    let size = filter.contentRect.size
    guard size.width > 1, size.height > 1 else { throw Stop("invalid_size") }
    let c = SCStreamConfiguration()
    let scale = min(CGFloat(filter.pointPixelScale), (stream ? 1440 : 4096) / max(size.width,size.height))
    c.width = max(2,Int((size.width*scale).rounded()))
    c.height = max(2,Int((size.height*scale).rounded()))
    c.showsCursor = false
    c.pixelFormat = kCVPixelFormatType_32BGRA
    c.ignoreShadowsSingleWindow = true
    let windowStream = stream && a["screen"] == nil
    if windowStream {
        c.shouldBeOpaque = false
        c.backgroundColor = CGColor.clear
    }
    c.minimumFrameInterval = CMTime(value:1,timescale:20)
    c.queueDepth = 3
    if !stream {
        let frame = try await SCScreenshotManager.captureImage(contentFilter:filter,configuration:c)
        if let did = a["screen"] as? UInt32 { try checkDisplayOwners(did, excluded: excludedPIDs) }
        guard let data = NSBitmapImageRep(cgImage:frame).representation(using:.png,properties:[:]) else { throw Stop("capture_failed") }
        send(["png":data.base64EncodedString()]); return
    }
    let sink = Frames(alpha: windowStream)
    let session = SCStream(filter:filter,configuration:c,delegate:sink)
    try session.addStreamOutput(sink,type:.screen,sampleHandlerQueue:sink.queue)
    do { try await session.startCapture() }
    catch { throw Stop("stream_stopped_\((error as NSError).code)") }
    // Static windows may not produce frames. Distinguish an idle source from a
    // stalled helper and serialize heartbeat writes with image data.
    let heartbeat = DispatchSource.makeTimerSource(queue: sink.queue)
    heartbeat.schedule(deadline: .now() + 2, repeating: 2)
    heartbeat.setEventHandler {
        guard CGPreflightScreenCaptureAccess() else {
            send(["error": "screen_recording_required"]); exit(1)
        }
        send(["alive": true])
    }
    heartbeat.resume()
    defer { heartbeat.cancel() }
    if ProcessInfo.processInfo.environment["CU_STREAM_DIAGNOSTIC"] == "1" { send(["ready":true]) }
    await withCheckedContinuation { (end: CheckedContinuation<Void,Never>) in
        DispatchQueue.global(qos:.utility).async { while readLine() != nil {} ; end.resume() }
    }
    try await session.stopCapture()
    withExtendedLifetime(sink) {}
}
func recognize(_ a: Object) throws {
    guard let encoded = a["png"] as? String, let data = Data(base64Encoded:encoded), let img = NSBitmapImageRep(data:data)?.cgImage else { throw Stop("image_unavailable") }
    let text = VNRecognizeTextRequest()
    text.recognitionLanguages = ["zh-Hans", "en-US"]
    let boxes = VNDetectRectanglesRequest()
    boxes.maximumObservations = 80; boxes.minimumSize = 0.008; boxes.minimumConfidence = 0.6
    try VNImageRequestHandler(cgImage:img).perform([text,boxes])
    func row(_ obs: VNDetectedObjectObservation, _ type: String, _ name: String) -> Object {
        let r = VNImageRectForNormalizedRect(obs.boundingBox,img.width,img.height)
        return ["kind":type,"text":name,"bounds":rect(CGRect(x:r.minX,y:CGFloat(img.height)-r.maxY,width:r.width,height:r.height))]
    }
    send(["regions":(text.results ?? []).map { row($0,"text",$0.topCandidates(1).first?.string ?? "") } + (boxes.results ?? []).map {row($0,"rectangle","")}])
}
