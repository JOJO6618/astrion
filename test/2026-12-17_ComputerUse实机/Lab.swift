import AppKit
import ScreenCaptureKit
import ApplicationServices

func send(_ o: Any) {
    let data = try! JSONSerialization.data(withJSONObject: o, options: [.sortedKeys])
    FileHandle.standardOutput.write(data + Data([10]))
}
func get(_ e: AXUIElement, _ key: String) -> CFTypeRef? {
    var v: CFTypeRef?
    AXUIElementCopyAttributeValue(e, key as CFString, &v)
    return v
}
func text(_ e: AXUIElement, _ key: String) -> String { get(e, key) as? String ?? "" }
func children(_ e: AXUIElement) -> [AXUIElement] { get(e,"AXChildren") as? [AXUIElement] ?? [] }
func area(_ e: AXUIElement, _ depth: Int = 0) -> AXUIElement? {
    if text(e,"AXRole") == "AXTextArea" { return e }
    if depth < 10 { for c in children(e) { if let r=area(c,depth+1) { return r } } }
    return nil
}
func board() {
    let pb=NSPasteboard.general
    let original=pb.changeCount
    var backup=[NSPasteboardItem]()
    for item in pb.pasteboardItems ?? [] {
        let saved=NSPasteboardItem()
        for t in item.types {
            guard let data=item.data(forType:t), data.count < 8_000_000, saved.setData(data,forType:t) else { send(["ready":false]); return }
        }
        backup.append(saved)
    }
    guard pb.changeCount==original else { send(["ready":false]); return }
    send(["ready":true]); _=readLine()
    let ours=pb.string(forType:.string)=="ASTRION_CU_ONLY_417"
    if ours { pb.clearContents(); if !backup.isEmpty { pb.writeObjects(backup) } }
    send(["restored":ours || pb.changeCount==original])
}
final class Meter: NSObject, SCStreamOutput {
    var frames=0, changes=0, last: UInt64=0
    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard let img=buffer.imageBuffer else { return }
        CVPixelBufferLockBaseAddress(img,.readOnly); defer { CVPixelBufferUnlockBaseAddress(img,.readOnly) }
        guard let ptr=CVPixelBufferGetBaseAddress(img) else { return }
        var sum:UInt64=0
        for y in stride(from:0,to:CVPixelBufferGetHeight(img),by:7) {
            let row=ptr.advanced(by:y*CVPixelBufferGetBytesPerRow(img)).assumingMemoryBound(to:UInt32.self)
            for x in stride(from:0,to:CVPixelBufferGetWidth(img),by:7) { sum &+= UInt64(row[x]) }
        }
        if frames>0 && last != sum { changes+=1 }; frames+=1;last=sum
    }
}
@main struct Lab {
    @MainActor static func main() async throws {
        NSApplication.shared.setActivationPolicy(.prohibited); _=NSScreen.screens
        let a=CommandLine.arguments
        switch a[1] {
        case "board": board()
        case "inventory":
            let ids=["com.apple.TextEdit","com.apple.calculator","org.astrion.test.DriverComparison"]
            send(["running":Dictionary(uniqueKeysWithValues:ids.map { ($0,NSRunningApplication.runningApplications(withBundleIdentifier:$0).map(\.processIdentifier)) }),"screens":NSScreen.screens.map { ($0.deviceDescription[.init("NSScreenNumber")] as? NSNumber)?.intValue ?? -1 }])
        case "stream":
            let did=UInt32(a[2])!, wid=UInt32(a[3])!, pid=Int32(a[4])!
            let all=try await SCShareableContent.excludingDesktopWindows(false,onScreenWindowsOnly:false)
            guard !CGDisplayIsBuiltin(did).boolValueForLab, did != CGMainDisplayID(), let d=all.displays.first(where:{$0.displayID==did}), let w=all.windows.first(where:{$0.windowID==wid && $0.owningApplication?.processID==pid}), d.frame.intersects(w.frame) else { send(["refused":true]);return }
            let filters=[SCContentFilter(display:d,excludingWindows:[]),SCContentFilter(desktopIndependentWindow:w)]
            var streams=[SCStream](),meters=[Meter]()
            let queue=DispatchQueue(label:"astrion.lab.frames")
            for f in filters {
                let opt=SCStreamConfiguration();opt.width=720;opt.height=450;opt.showsCursor=false;opt.capturesAudio=false;opt.pixelFormat=kCVPixelFormatType_32BGRA;opt.minimumFrameInterval=CMTime(value:1,timescale:30)
                let sc=SCStream(filter:f,configuration:opt,delegate:nil);let meter=Meter();meters.append(meter)
                try sc.addStreamOutput(meter,type:.screen,sampleHandlerQueue:queue);try await sc.startCapture();streams.append(sc)
            }
            send(["ready":true]);try await Task.sleep(nanoseconds:2_400_000_000)
            for sc in streams { try await sc.stopCapture() }
            queue.sync { send(meters.map { ["frames":$0.frames,"changes":$0.changes] }) }
        default:
            guard let p=Int32(a[2]), let app=NSRunningApplication(processIdentifier:p),app.bundleIdentifier=="com.apple.TextEdit" else {send(["refused":true]);return}
            let ax=AXUIElementCreateApplication(p)
            let wins=(get(ax,"AXWindows") as? [AXUIElement]) ?? []
            guard wins.count==1,let w=wins.first,text(w,"AXTitle").contains("AstrionBench417") else {send(["refused":true]);return}
            if a[1]=="quit" {send(["terminated":app.terminate()]);return}
            if a[1]=="min" || a[1]=="restore" {send(["ok":AXUIElementSetAttributeValue(w,"AXMinimized" as CFString,(a[1]=="min" ? kCFBooleanTrue : kCFBooleanFalse)) == .success]);return}
            guard let field=area(w) else { send(["noArea":true]);return }
            if a[1]=="select" {
                var range=CFRange(location:0,length:7)
                _=AXUIElementSetAttributeValue(field,"AXFocused" as CFString,kCFBooleanTrue)
                let ok=AXUIElementSetAttributeValue(field,"AXSelectedTextRange" as CFString,AXValueCreate(.cfRange,&range)!) == .success
                send(["ok":ok,"selected":text(field,"AXSelectedText")=="Astrion"]);return
            }
            let s=text(field,"AXValue")
            send(["hasPaste":s.contains("ASTRION_CU_ONLY_417"),"hasType":s.contains("星河实验"),"length":s.utf16.count,"dock":app.activationPolicy == .regular,"active":app.isActive,"minimized":get(w,"AXMinimized") as? Bool ?? false,"menu":(get(ax,"AXMenuBar").map { children($0 as! AXUIElement).map{text($0,"AXTitle")} } ?? [])] as [String:Any])
        }
    }
}
extension boolean_t { var boolValueForLab: Bool { self != 0 } }
