import AppKit

// This helper cannot target an existing user document. Keep the caller-bound test path exact.
@_silgen_name("_AXUIElementGetWindow")
func windowNumber(_ element: AXUIElement, _ id: UnsafeMutablePointer<CGWindowID>) -> AXError
func wid(_ e: AXUIElement) -> UInt32 {
    var id: UInt32 = 0
    _ = windowNumber(e, &id)
    return id
}
func attr(_ e: AXUIElement, _ name: String) -> CFTypeRef? {
    var v: CFTypeRef?
    AXUIElementCopyAttributeValue(e, name as CFString, &v)
    return v
}
func str(_ e: AXUIElement, _ name: String) -> String { attr(e, name) as? String ?? "" }
func role(_ e: AXUIElement) -> String { str(e, "AXRole") }
func children(_ e: AXUIElement) -> [AXUIElement] { attr(e, "AXChildren") as? [AXUIElement] ?? [] }
func emit(_ row: [String: Any]) -> Never {
    let encoded = try! JSONSerialization.data(withJSONObject: row)
    FileHandle.standardOutput.write(encoded + Data([10]))
    exit(0)
}
func require(_ ok: Bool, _ reason: String) {
    if !ok { emit(["error": reason]) }
}
func items(_ e: AXUIElement, role name: String, depth: Int = 0) -> [AXUIElement] {
    if role(e) == name { return [e] }
    guard depth < 16, role(e) != "AXMenuBar" else { return [] }
    return children(e).flatMap { items($0, role: name, depth: depth + 1) }
}
let args = CommandLine.arguments
let pid = pid_t(args[1])!, id = UInt32(args[2])!, op = args[3]
let url = URL(fileURLWithPath: "_experiments/cu-menu-lab/MenuLab417.rtf").resolvingSymlinksInPath()
let app = NSRunningApplication(processIdentifier: pid)
require(app?.bundleIdentifier == "com.microsoft.Word" && app?.isTerminated == false, "not_word")
let root = AXUIElementCreateApplication(pid)
AXUIElementSetMessagingTimeout(root, 0.6)
let windows = attr(root, "AXWindows") as? [AXUIElement] ?? []
guard let doc = windows.first(where: { wid($0) == id }),
      let file = URL(string: str(doc, "AXDocument")), file.isFileURL,
      file.resolvingSymlinksInPath().path == url.path else { emit(["error":"not_test_doc"]) }
let dialogs = windows.filter { str($0, "AXSubrole") == "AXDialog" && attr($0, "AXModal") as? Bool == true }
let layer = Int(CGWindowLevelForKey(.popUpMenuWindow))
let layers = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], 0) as? [[String: Any]] ?? []
let rects = layers.compactMap { w -> CGRect? in
    guard w["kCGWindowOwnerPID"] as? Int32 == pid, w["kCGWindowLayer"] as? Int == layer,
          let b = w["kCGWindowBounds"] as? [String: Any], let r = CGRect(dictionaryRepresentation: b as CFDictionary),
          r.width > 20, r.height > 15 else { return nil }
    return r
}
func menuAt(_ r: CGRect) -> AXUIElement? {
    var element: AXUIElement?
    _ = AXUIElementCopyElementAtPosition(root, Float(r.midX), Float(r.minY + 14), &element)
    for _ in 0..<5 {
        guard let e = element else { return nil }
        if role(e) == "AXMenu" { return e }
        guard let parent = attr(e, "AXParent"), CFGetTypeID(parent) == AXUIElementGetTypeID() else { return nil }
        element = (parent as! AXUIElement)
    }
    return nil
}
let menus = rects.compactMap(menuAt)
let commands = menus.flatMap(children).filter { role($0) == "AXMenuItem" }
let fontNames = ["字体…", "字体...", "字体", "Font…", "Font...", "Font", "字体(F)...", "字体(F)…"]
let fonts = commands.filter { fontNames.contains(str($0, "AXTitle")) }
var row: [String:Any] = ["menuWindows":rects.count, "menus":menus.count, "items":commands.count,
                        "fonts":fonts.count, "dialogs":dialogs.count, "active":app?.isActive == true,
                        "windows":windows.count, "main":attr(doc, "AXMain") as? Bool == true]
if !commands.isEmpty {
    row["fontCandidates"] = commands.map { str($0,"AXTitle") }.filter { $0.hasPrefix("字体") || $0.hasPrefix("Font") }
}
if op == "cancelMenu" || op == "font" {
    require(windows.count == 1 && menus.count == 1 && dialogs.isEmpty && app?.isActive == false, "menu_changed")
    if op == "font" {
        require(fonts.count == 1 && attr(fonts[0],"AXEnabled") as? Bool == true, "font_unavailable")
        row["press"] = AXUIElementPerformAction(fonts[0], "AXPress" as CFString).rawValue
    } else {
        row["cancel"] = AXUIElementPerformAction(menus[0], "AXCancel" as CFString).rawValue
    }
} else if let dialog = dialogs.first {
    let font = ["字体", "Font"].contains(str(dialog, "AXTitle"))
    row["fontDialog"] = font
    row["dialogID"] = wid(dialog)
    if op == "cancelFont" {
        require(font && dialogs.count == 1 && windows.count == 2 && wid(dialog) == UInt32(args[4]), "unexpected_dialog")
        let buttons = items(dialog, role: "AXButton").filter { ["取消", "Cancel"].contains(str($0,"AXTitle")) }
        require(buttons.count == 1, "no_cancel_button")
        row["cancel"] = AXUIElementPerformAction(buttons[0], "AXPress" as CFString).rawValue
    }
} else if rects.isEmpty && windows.count == 1 {
    let areas = items(doc, role: "AXTextArea").filter { str($0, "AXValue").contains("Astrion MenuLab 417") }
    row["areas"] = areas.count
    if areas.count == 1 {
        let area = areas[0]
        var range = CFRange(location: 0, length: 7)
        let value = AXValueCreate(.cfRange, &range)!
        if op == "select" {
            require(app?.isActive == false, "operator_active")
            row["setRange"] = AXUIElementSetAttributeValue(area, "AXSelectedTextRange" as CFString, value).rawValue
        }
        row["selected"] = str(area, "AXSelectedText") == "Astrion"
        var result: CFTypeRef?
        if AXUIElementCopyParameterizedAttributeValue(area, "AXBoundsForRange" as CFString, value, &result) == .success,
           let found = result, CFGetTypeID(found) == AXValueGetTypeID() {
            var r = CGRect.zero
            if AXValueGetValue(found as! AXValue, .cgRect, &r), r.width > 0 && r.height > 0 {
                row["point"] = [r.midX, r.midY]
            }
        }
    }
}
emit(row)
