import AppKit

// The foreground helper owns the down/up pair. The parent permits one
// point at a time. EOF is cancellation, including when the parent exits.
func drag(_ a: Object, _ app: NSRunningApplication, _ id: UInt32) throws -> Object {
    guard let x=a["x"] as? Double, let y=a["y"] as? Double, let tx=a["tx"] as? Double,
          let ty=a["ty"] as? Double, let target=a["target"] as? UInt32,
          let pid=a["targetPid"] as? Int32, let fingerprint=a["targetInstance"] as? String,
          a["real"] as? Bool == true else { throw Stop("invalid_drag") }
    let source=CGPoint(x:x,y:y), destination=CGPoint(x:tx,y:ty)
    let mouse = dragButton(a)
    let kinds: [CGEventType] = mouse == .left ? [.leftMouseDown,.leftMouseDragged,.leftMouseUp] : mouse == .right ? [.rightMouseDown,.rightMouseDragged,.rightMouseUp] : [.otherMouseDown,.otherMouseDragged,.otherMouseUp]
    let receiver = try application(["pid":pid,"instance":fingerprint])
    func post(_ index:Int, _ point:CGPoint) throws {
        guard let event=CGEvent(mouseEventSource:nil,mouseType:kinds[index],mouseCursorPosition:point,mouseButton:mouse) else { throw Stop("mouse_unavailable") }
        event.post(tap:.cghidEventTap)
    }
    func visible() -> Bool { !app.isTerminated && !receiver.isTerminated && hit(destination,target) }
    send(["ready":true])
    guard readLine()=="next", visible(), hit(source,id) else { throw Stop("drag_interrupted") }
    var last=source
    try post(0,last)
    defer { try? post(2,last) }
    for i in 1...24 {
        send(["progress":Double(i-1)/24])
        guard readLine()=="next", visible() else { throw Stop("drag_interrupted") }
        last=CGPoint(x:x+(tx-x)*Double(i)/24,y:y+(ty-y)*Double(i)/24)
        try post(1,last)
    }
    return ["real_pointer":true,"progress":1,"effect":"unverifiable"]
}
private func dragButton(_ a: Object) -> CGMouseButton {
    let b=a["button"] as? String
    return b == "right" ? .right : b == "middle" ? .center : .left
}
// An interrupted Cua background gesture must never release on the system desktop.
func endBackgroundDrag(_ a: Object, _ app: NSRunningApplication, _ id: UInt32) throws -> Object {
    let mouse=dragButton(a)
    let kind:NSEvent.EventType = mouse == .left ? .leftMouseUp : mouse == .right ? .rightMouseUp : .otherMouseUp
    guard let x=a["x"] as? Double, let y=a["y"] as? Double,
          let event=NSEvent.mouseEvent(with:kind, location:.zero, modifierFlags:[], timestamp:ProcessInfo.processInfo.systemUptime, windowNumber:Int(id),context:nil,eventNumber:417,clickCount:1,pressure:0)?.cgEvent else { throw Stop("release_unavailable") }
    event.location=CGPoint(x:x,y:y)
    event.setIntegerValueField(.mouseEventButtonNumber,value:Int64(mouse.rawValue))
    event.setIntegerValueField(.mouseEventWindowUnderMousePointer,value:Int64(id))
    event.postToPid(app.processIdentifier)
    return ["released":true]
}
