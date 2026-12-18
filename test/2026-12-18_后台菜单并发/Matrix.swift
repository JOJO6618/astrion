import AppKit
import SwiftUI

// Test-only macOS process. Commands and results never share an event queue with the control pad.
func reply(_ row: [String: Any]) {
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: row) + Data([10]))
}

final class Editor: NSTextView {
    var options: NSMenu!
    override func menu(for event: NSEvent) -> NSMenu? { options }
}

struct Choice: View {
    let onSelect: () -> Void
    var body: some View {
        Menu("SwiftMenu417") {
            Button("Select417", action: onSelect)
            Button("Other417") {}
        }.accessibilityLabel("SwiftMenu417")
    }
}

final class Matrix: NSObject, NSApplicationDelegate, NSMenuDelegate, NSToolbarDelegate, NSComboBoxDelegate {
    var window: NSWindow!
    let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    let pull = NSPopUpButton(frame: .zero, pullsDown: true)
    let combo = NSComboBox(frame: .zero)
    let popover = NSPopover()
    let editor = Editor(frame: .zero)
    var menus = [NSMenu]()
    var hits = 0, opens = 0, closes = 0, depth = 0, comboOpens = 0, popOpens = 0
    var points = [String: [Double]]()
    let toolbarId = NSToolbarItem.Identifier("Tools417")
    var toolbarButton: NSButton!
    var toolbar: NSToolbar!
    var menuBar: NSMenu!
    var segment: NSSegmentedControl!
    let pid = ProcessInfo.processInfo.processIdentifier
    let did = UInt32(CommandLine.arguments[1])!
    var caseName = CommandLine.arguments[2]

    func leaf(_ m: NSMenu) {
        let item = m.addItem(withTitle: "Select417", action: #selector(mark), keyEquivalent: "")
        item.target = self
    }
    func menu(_ nested: Bool = false) -> NSMenu {
        let m = NSMenu(title: "Options417")
        m.autoenablesItems = false
        m.delegate = self
        menus.append(m)
        if nested {
            let item = m.addItem(withTitle: "More417", action: nil, keyEquivalent: "")
            item.submenu = menu()
        } else { leaf(m) }
        m.addItem(withTitle: "Other417", action: nil, keyEquivalent: "")
        return m
    }
    func add(_ v: NSView, _ label: String, _ x: Double, _ y: Double, _ width: Double = 185, _ height: Double = 32) {
        v.frame = NSRect(x: x, y: y, width: width, height: height)
        v.setAccessibilityLabel(label)
        window.contentView!.addSubview(v)
        savePoint(v, label)
    }
    func savePoint(_ v: NSView, _ label: String) {
        guard v.window != nil else { return }
        let p = v.convert(NSPoint(x: v.bounds.midX, y: v.bounds.midY), to: nil)
        points[label] = [p.x, window.frame.height - p.y]
    }
    func button(_ title: String, _ action: Selector) -> NSButton {
        NSButton(title: title, target: self, action: action)
    }
    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] { [toolbarId] }
    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] { [toolbarId] }
    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        let item = NSToolbarItem(itemIdentifier: id)
        item.label = "Toolbar417"
        toolbarButton = button("Toolbar417", #selector(openMenu(_:)))
        toolbarButton.bezelStyle = .texturedRounded
        toolbarButton.sizeToFit()
        item.view = toolbarButton
        return item
    }
    func applicationDidFinishLaunching(_ note: Notification) {
        guard let screen = NSScreen.screens.first(where: {
            ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value == did
        }) else { reply(["error":"screen"]); exit(2) }
        let pos = NSPoint(x:screen.visibleFrame.minX+24, y:screen.visibleFrame.minY+65)
        let rect = NSRect(origin:pos, size:NSSize(width:690,height:368))
        window = NSWindow(contentRect:rect,styleMask:[.titled,.closable,.resizable],backing:.buffered,defer:false)
        window.title = "Matrix417 Native"
        window.isReleasedWhenClosed = false
        toolbar = NSToolbar(identifier: "MatrixToolbar417")
        toolbar.displayMode = .iconOnly
        toolbar.delegate = self
        window.toolbar = toolbar
        window.setFrameOrigin(pos)
        menuBar = NSMenu()
        let app = menuBar.addItem(withTitle:"Matrix417",action:nil,keyEquivalent:"")
        app.submenu = NSMenu(title:"Matrix417")
        let heading = menuBar.addItem(withTitle:"Lab417",action:nil,keyEquivalent:"")
        let m = menu()
        m.title = "Lab417"
        heading.submenu = m
        NSApp.mainMenu = menuBar
        popup.addItems(withTitles:["Initial417","Select417"])
        pull.addItems(withTitles:["Pull417","Select417"])
        for (index, control) in [popup,pull].enumerated() {
            control.target = self
            control.action = #selector(mark)
            control.menu?.delegate = self
            if let menu = control.menu { menus.append(menu) }
            add(control, index == 0 ? "Popup417" : "Pull417", 22 + 215 * Double(index), 292)
        }
        combo.addItems(withObjectValues:["Initial417","Select417"])
        combo.stringValue = "Initial417"
        combo.delegate = self
        add(combo,"Combo417",452,292)
        let swift = NSHostingView(rootView: Choice { [weak self] in self?.mark() })
        add(swift,"SwiftMenu417",22,222)
        add(button("Nested417",#selector(openNested(_:))),"Nested417",237,222)
        add(button("Button417",#selector(mark)),"Button417",452,222)
        add(button("Popover417",#selector(openPopover(_:))),"Popover417",22,152)
        add(button("Sheet417",#selector(openSheet)),"Sheet417",237,152)
        segment = NSSegmentedControl(labels:["Segment417"],trackingMode:.momentary,target:nil,action:nil)
        segment.setMenu(menu(),forSegment:0)
        segment.setShowsMenuIndicator(true,forSegment:0)
        add(segment,"Segment417",452,152)
        editor.options = menu()
        editor.string = "Matrix417 Native Text"
        editor.setSelectedRange(NSRange(location:0,length:9))
        add(editor,"Editor417",22,42,305,70)
        add(button("Color417",#selector(openColor)),"Color417",452,65)
        window.initialFirstResponder = caseName == "space" ? popup : editor
        window.orderBack(nil)
        window.displayIfNeeded()
        if caseName == "space" { _ = window.makeFirstResponder(popup) }
        savePoint(toolbarButton,"Toolbar417")
        let modes: [RunLoop.Mode] = [.default,.eventTracking,.modalPanel]
        DispatchQueue.global().async {
            while let line = readLine() {
                RunLoop.main.perform(inModes:modes) { self.command(line) }
                CFRunLoopWakeUp(CFRunLoopGetMain())
            }
            exit(0)
        }
        DispatchQueue.global().asyncAfter(deadline:.now()+80) { exit(0) }
        command("ready")
    }
    @objc func mark() { hits += 1 }
    @objc func openMenu(_ sender: NSButton) { menu().popUp(positioning:nil,at:.zero,in:sender) }
    @objc func openNested(_ sender: NSButton) { menu(true).popUp(positioning:nil,at:.zero,in:sender) }
    @objc func openPopover(_ sender: NSButton) {
        let vc = NSViewController()
        vc.view = button("Select417",#selector(mark))
        vc.view.frame = NSRect(x:0,y:0,width:160,height:48)
        popover.behavior = .transient
        popover.contentViewController = vc
        popover.show(relativeTo:sender.bounds, of:sender, preferredEdge:.minY)
        popOpens += 1
    }
    @objc func openSheet() {
        let alert = NSAlert()
        alert.messageText = "Matrix417 Sheet"
        alert.addButton(withTitle:"Select417")
        alert.beginSheetModal(for:window) { _ in self.mark() }
    }
    @objc func openColor() {
        let panel = NSColorPanel.shared
        panel.setFrameOrigin(NSPoint(x:window.frame.maxX+15,y:window.frame.minY+5))
        panel.orderFront(nil)
    }
    func menuWillOpen(_ menu: NSMenu) { opens += 1; depth += 1 }
    func menuDidClose(_ menu: NSMenu) { closes += 1; depth -= 1 }
    func comboBoxWillPopUp(_ notification: Notification) { comboOpens += 1 }
    func command(_ line: String) {
        if line == "quit" { exit(0) }
        if line == "cancel" { for m in menus { m.cancelTracking() } }
        var row: [String:Any] = ["pid":pid,"id":window.windowNumber,"hits":hits,"depth":depth,"opens":opens,"closes":closes,"comboOpens":comboOpens,"popOpens":popOpens,"popover":popover.isShown,"sheet":window.attachedSheet != nil,"color":NSColorPanel.sharedColorPanelExists && NSColorPanel.shared.isVisible,"popup":popup.indexOfSelectedItem,"combo":combo.indexOfSelectedItem,"front":NSApp.isActive,"key":window.isKeyWindow]
        if line == "ready" { row["points"] = points }
        reply(row)
    }
}
let app = NSApplication.shared
let owner = Matrix()
app.setActivationPolicy(.accessory)
app.delegate = owner
app.run()
