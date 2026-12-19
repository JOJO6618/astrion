import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

typealias Object = [String: Any]
struct Stop: Error { let code: String; init(_ code: String) { self.code = code } }
func send(_ value: Object) {
    guard var data = try? JSONSerialization.data(withJSONObject: value) else { return }
    data.append(10)
    FileHandle.standardOutput.write(data)
}
func decode(_ line: String) throws -> Object {
    guard let obj = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? Object else { throw Stop("invalid_request") }
    return obj
}
func rect(_ r: CGRect) -> Object { ["x":r.minX, "y":r.minY, "width":r.width, "height":r.height] }
func startTime(_ app: NSRunningApplication) -> String? {
    var keys = [CTL_KERN,KERN_PROC,KERN_PROC_PID,app.processIdentifier]
    var proc = kinfo_proc(), size = MemoryLayout<kinfo_proc>.stride
    if sysctl(&keys,4,&proc,&size,nil,0) == 0, size > 0 {
        let time = proc.kp_proc.p_starttime
        if time.tv_sec > 0 { return "\(time.tv_sec).\(time.tv_usec)" }
    }
    return app.launchDate.map { String($0.timeIntervalSince1970) }
}
func instance(_ app: NSRunningApplication) -> String {
    "\(app.processIdentifier):\(startTime(app) ?? "unknown"):\(app.bundleURL?.path ?? "")"
}
func describe(_ app: NSRunningApplication) -> Object {
    ["pid":Int(app.processIdentifier), "instance":instance(app), "bundle":app.bundleIdentifier ?? "", "path":app.bundleURL?.path ?? "", "name":app.localizedName ?? "", "hidden":app.isHidden, "front":app.isActive, "known":startTime(app) != nil,
     "ownedByHost": AstrionIdentity.protected(pid: app.processIdentifier)]
}
func screens() -> [Object] {
    let top = CGDisplayBounds(CGMainDisplayID()).height
    return NSScreen.screens.compactMap { s in
        guard let id = s.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? UInt32,
              let mode = CGDisplayCopyDisplayMode(id) else { return nil }
        let f = s.visibleFrame
        return ["id":id,"name":s.localizedName,"serial":CGDisplaySerialNumber(id),"vendor":CGDisplayVendorNumber(id),
                "primary":id == CGMainDisplayID(),"builtin":CGDisplayIsBuiltin(id) != 0,
                "uuid":CGDisplayCreateUUIDFromDisplayID(id).map { CFUUIDCreateString(nil, $0.takeRetainedValue()) as String } ?? "",
                "bounds":rect(CGDisplayBounds(id)),"work":rect(CGRect(x:f.minX,y:top-f.maxY,width:f.width,height:f.height)),
                "scale":s.backingScaleFactor,"pixel_width":mode.pixelWidth,"pixel_height":mode.pixelHeight]
    }
}
func windows(_ option: CGWindowListOption = .optionAll) -> [Object] {
    let displays = NSScreen.screens.compactMap { ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? UInt32).map { CGDisplayBounds($0) } }
    let rows = CGWindowListCopyWindowInfo([option,.excludeDesktopElements], kCGNullWindowID) as? [Object] ?? []
    return rows.compactMap { row in
        guard let pid = row["kCGWindowOwnerPID"] as? Int, let id = row["kCGWindowNumber"] as? Int,
              let dict = row["kCGWindowBounds"] as? [String: NSNumber], let frame = CGRect(dictionaryRepresentation: dict as CFDictionary),
              row["kCGWindowLayer"] as? Int == 0, frame.width > 1, frame.height > 1 else { return nil }
        // WindowServer exposes per-application menu bar replicas at layer 0.
        if row["kCGWindowIsOnscreen"] as? Bool != true, frame.height <= 40,
           displays.contains(where: { $0.origin == frame.origin && $0.width == frame.width }) { return nil }
        return ["pid":pid,"id":id,"title":row["kCGWindowName"] as? String ?? "", "bounds":rect(frame), "onScreen":row["kCGWindowIsOnscreen"] as? Bool ?? false]
    }
}
func inventory() -> Object {
    let rows = windows()
    let ids = Set(rows.compactMap { $0["pid"] as? Int })
    let apps = NSWorkspace.shared.runningApplications.filter { app in
        app.activationPolicy == .regular || ids.contains(Int(app.processIdentifier))
    }
    let cursor = CGEvent(source: nil)?.location ?? .zero
    return ["apps":apps.map(describe),"windows":rows,"screens":screens(),"cursor":["x":cursor.x,"y":cursor.y]]
}
func application(_ args: Object) throws -> NSRunningApplication {
    guard let pid = args["pid"] as? Int32, pid > 1, let app = NSRunningApplication(processIdentifier: pid),
          !app.isTerminated, startTime(app) != nil, instance(app) == args["instance"] as? String else { throw Stop("application_changed") }
    guard !AstrionIdentity.protected(pid: app.processIdentifier) else { throw Stop("self_window") }
    return app
}
@_silgen_name("_AXUIElementGetWindow")
func windowID(_ element: AXUIElement, _ id: UnsafeMutablePointer<CGWindowID>) -> AXError
func axID(_ element: AXUIElement) -> UInt32 {
    var id: UInt32 = 0
    return windowID(element, &id) == .success ? id : 0
}
func get(_ e: AXUIElement, _ attribute: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(e, attribute as CFString, &value) == .success ? value : nil
}
func set(_ e: AXUIElement, _ key: String, _ value: CFTypeRef) throws {
    guard AXUIElementSetAttributeValue(e, key as CFString, value) == .success else { throw Stop("attribute_not_writable") }
}
func windowAction(_ op: String, _ a: Object) throws -> Object {
    let app = try application(a)
    let root = AXUIElementCreateApplication(app.processIdentifier)
    AXUIElementSetMessagingTimeout(root, 1.2)
    guard let elements = get(root,"AXWindows") as? [AXUIElement] else { throw Stop("ax_windows_unavailable") }
    let ids = elements.map(axID)
    if op == "window_membership" {
        // A partial enumeration cannot prove absence. Display management
        // needs identifiers only, never AXDocument or the window contents.
        guard !ids.contains(0) else { throw Stop("ax_windows_unavailable") }
        return ["ids":ids]
    }
    if op == "window_ids" {
        return ["windows":elements.map { e -> Object in
            ["id":axID(e),"minimized":get(e,"AXMinimized") as? Bool ?? false,
             "document":get(e,"AXDocument") as? String ?? ""]
        }]
    }
    if ["quit_app","force_quit_app","check_app"].contains(op) {
        guard let expected = a["allowed"] as? [UInt32], !ids.contains(0), Set(ids).isSubset(of:Set(expected)),
              windows(.optionOnScreenOnly).filter({ $0["pid"] as? Int == Int(app.processIdentifier) }).allSatisfy({ expected.contains(UInt32($0["id"] as? Int ?? 0)) }) else { throw Stop("application_windows_changed") }
        if op == "check_app" { return ["verified":true] }
        guard op == "quit_app" ? app.terminate() : app.forceTerminate() else { throw Stop("quit_rejected") }
        return ["requested":true]
    }
    guard let id = a["id"] as? UInt32, id != 0, let n = ids.firstIndex(of:id) else { throw Stop("window_changed") }
    let w = elements[n]
    let minimized = get(w,"AXMinimized") as? Bool ?? false
    let fullscreen = get(w,"AXFullScreen") as? Bool ?? false
    func press(_ key: String) throws {
        guard let button = get(w,key), CFGetTypeID(button) == AXUIElementGetTypeID(),
              AXUIElementPerformAction(button as! AXUIElement, "AXPress" as CFString) == .success else { throw Stop("control_unavailable") }
    }
    switch op {
    case "inspect": return ["minimized":minimized,"fullscreen":fullscreen,"windows":ids]
    case "activate":
        if minimized { try set(w,"AXMinimized",kCFBooleanFalse) }
        if app.isHidden { _ = app.unhide() }
        guard app.activate(options:[.activateIgnoringOtherApps]), AXUIElementPerformAction(w,"AXRaise" as CFString) == .success else { throw Stop("activate_failed") }
    case "minimize", "restore": try set(w,"AXMinimized",op == "minimize" ? kCFBooleanTrue : kCFBooleanFalse)
    case "fullscreen", "exit_fullscreen": try set(w,"AXFullScreen",op == "fullscreen" ? kCFBooleanTrue : kCFBooleanFalse)
    case "close": try press("AXCloseButton")
    case "select_text": return try selectText(w, a)
    case "move_pointer": return try pointer(a, app, id)
    case "drag": return try drag(a,app,id)
    case "end_drag": return try endBackgroundDrag(a,app,id)
    default: throw Stop("unknown_window_operation")
    }
    return ["requested":true]
}
func selectText(_ window: AXUIElement, _ a: Object) throws -> Object {
    var budget = 2500, fields = [AXUIElement]()
    func visit(_ e: AXUIElement, _ depth: Int) {
        guard budget > 0, depth < 20 else { return }
        budget -= 1
        if get(e,"AXSelectedTextRange") != nil, get(e,"AXValue") is String { fields.append(e); return }
        for child in get(e,"AXChildren") as? [AXUIElement] ?? [] { visit(child, depth+1) }
    }
    visit(window,0)
    let candidates = fields.count == 1 ? fields : fields.filter { get($0,"AXFocused") as? Bool == true }
    guard candidates.count == 1, let field = candidates.first, let value = get(field,"AXValue") as? String else { throw Stop("ambiguous_text_field") }
    let s = value as NSString
    var selection = CFRange(location:a["location"] as? Int ?? -1, length:a["length"] as? Int ?? -1)
    if a["all"] as? Bool == true { selection = CFRange(location:0,length:s.length) }
    else if let text = a["text"] as? String, !text.isEmpty {
        let occurrence = a["occurrence"] as? Int ?? 1
        guard (1...10000).contains(occurrence) else { throw Stop("bad_occurrence") }
        var offset = 0
        for _ in 0..<occurrence {
            let r = s.range(of:text, options:.literal, range:NSRange(location:offset,length:s.length-offset))
            guard r.location != NSNotFound else { throw Stop("text_not_found") }
            selection = CFRange(location:r.location, length:r.length); offset = NSMaxRange(r)
        }
    }
    guard selection.location >= 0, selection.location <= s.length, selection.length >= 0, selection.length <= s.length-selection.location,
          let v = AXValueCreate(.cfRange,&selection) else { throw Stop("invalid_text_range") }
    try set(field,"AXSelectedTextRange",v)
    var actual = CFRange()
    guard let read = get(field,"AXSelectedTextRange"), CFGetTypeID(read) == AXValueGetTypeID(), AXValueGetValue(read as! AXValue,.cfRange,&actual), actual.location == selection.location, actual.length == selection.length else { throw Stop("selection_unverified") }
    return ["verified":true,"location":actual.location,"length":actual.length]
}
func hit(_ p: CGPoint, _ id: UInt32) -> Bool {
    NSWindow.windowNumber(at:NSPoint(x:p.x,y:CGDisplayBounds(CGMainDisplayID()).height-p.y),belowWindowWithWindowNumber:0) == Int(id)
}
func pointer(_ a: Object, _ app: NSRunningApplication, _ id: UInt32) throws -> Object {
    guard let x = a["x"] as? Double, let y = a["y"] as? Double else { throw Stop("missing_point") }
    let p = CGPoint(x:x,y:y)
    if a["real"] as? Bool == true {
        guard hit(p,id) else { throw Stop("window_occluded") }
        guard CGWarpMouseCursorPosition(p) == .success else { throw Stop("pointer_unavailable") }
        let end = CGEvent(source:nil)?.location
        return ["real_pointer":true, "verified":end == p]
    }
    guard let event = NSEvent.mouseEvent(with:.mouseMoved, location:.zero, modifierFlags:[],timestamp:ProcessInfo.processInfo.systemUptime,windowNumber:Int(id),context:nil,eventNumber:417,clickCount:0,pressure:0)?.cgEvent else { throw Stop("background_unavailable") }
    event.location = p; event.postToPid(app.processIdentifier)
    return ["real_pointer":false,"hover":"dispatched_unverified"]
}
@main struct Host {
    static func main() async {
        do {
            if CommandLine.arguments.dropFirst().first == "script" { try runScript(); return }
            if CommandLine.arguments.dropFirst().first == "permission-panel" { try runPermissionPanel(); return }
            let app = NSApplication.shared
            app.setActivationPolicy(.prohibited)
            guard let line = readLine() else { return }
            let a = try decode(line), op = a["op"] as? String ?? ""
            switch op {
            case "inventory": send(inventory())
            case "status": send(["accessibility":AXIsProcessTrusted(),"screen_recording":CGPreflightScreenCaptureAccess()])
            case "pasteboard": send(["changeCount":NSPasteboard.general.changeCount,"types":NSPasteboard.general.types?.map(\.rawValue) ?? []])
            case "resolve":
                guard let bundle = a["bundle"] as? String, let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier:bundle), let b = Bundle(url:url), b.bundleIdentifier == bundle else { throw Stop("application_not_found") }
                guard !AstrionIdentity.launchTargetsHost(url) else { throw Stop("self_window") }
                send(["name":url.deletingPathExtension().lastPathComponent,"path":url.path,"bundle":bundle])
            case "installed":
                let urls = ["/Applications","/System/Applications","/System/Applications/Utilities",NSHomeDirectory()+"/Applications"].flatMap { (try? FileManager.default.contentsOfDirectory(at:URL(fileURLWithPath:$0),includingPropertiesForKeys:nil)) ?? [] }
                send(["installed":urls.filter { $0.pathExtension == "app" }.compactMap { url -> Object? in
                    guard let bundle = Bundle(url:url)?.bundleIdentifier else { return nil }
                    return ["bundle_id":bundle,"name":url.deletingPathExtension().lastPathComponent]
                }])
            case "stream", "capture": try await capture(a, stream:op == "stream")
            case "recognize": try recognize(a)
            default: send(try windowAction(op,a))
            }
        } catch { send(["error":(error as? Stop)?.code ?? "native_operation_failed"]) }
    }
}
