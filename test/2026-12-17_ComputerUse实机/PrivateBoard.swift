import AppKit
import ApplicationServices
NSApplication.shared.setActivationPolicy(.prohibited)
if CommandLine.arguments.count == 1 {
    let board=NSPasteboard.withUniqueName()
    let value="Astrion isolated paste 417"
    let wrote=board.setString(value,forType:.string)
    let read=board.string(forType:.string)==value
    let target=NSTextView(frame:.init(x:0,y:0,width:300,height:100))
    let pasted=target.readSelection(from:board,type:.string) && target.string==value
    board.releaseGlobally()
    print("{\"write\":\(wrote),\"read\":\(read),\"paste\":\(pasted)}")
} else {
    let pid=Int32(CommandLine.arguments[1])!
    guard NSRunningApplication(processIdentifier:pid)?.bundleIdentifier=="com.apple.TextEdit" else { exit(1) }
    func get(_ e: AXUIElement,_ name: String)->CFTypeRef? { var v:CFTypeRef?; AXUIElementCopyAttributeValue(e,name as CFString,&v); return v }
    let wins=get(AXUIElementCreateApplication(pid),"AXWindows") as! [AXUIElement]
    guard wins.count==1, (get(wins[0],"AXTitle") as? String)?.contains("AstrionBench417")==true else {exit(2)}
    func inspect(_ e: AXUIElement) {
        if get(e,"AXRole") as? String == "AXTextArea" {
            var result=[String:Int]()
            for attr in ["AXVisibleCharacterRange","AXSelectedTextRange"] {
                if let val=get(e,attr) { var r=CFRange(); if AXValueGetValue(val as! AXValue,.cfRange,&r){result[attr]=r.location;result[attr+"Length"]=r.length} }
            }
            print(String(data:try! JSONSerialization.data(withJSONObject:result),encoding:.utf8)!); exit(0)
        }
        for c in get(e,"AXChildren") as? [AXUIElement] ?? [] {inspect(c)}
    }
    inspect(wins[0]);exit(3)
}
