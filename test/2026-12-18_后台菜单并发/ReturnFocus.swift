import AppKit

// During isolated browser setup only. Never take focus away from a third application.
let args = CommandLine.arguments
let prior = NSRunningApplication(processIdentifier: Int32(args[1])!)
let child = NSRunningApplication(processIdentifier: Int32(args[2])!)
guard let source = prior, ["com.astrion.desktop", "com.astrion.computeruse"].contains(source.bundleIdentifier ?? ""),
      let sample = child, ["com.google.Chrome", "com.github.Electron"].contains(sample.bundleIdentifier ?? ""),
      sample.isActive, !source.isTerminated, NSEvent.pressedMouseButtons == 0,
      CGEventSource.secondsSinceLastEventType(.hidSystemState,eventType:.keyDown) > 2,
      CGEventSource.secondsSinceLastEventType(.hidSystemState,eventType:.leftMouseDown) > 1,
      NSWorkspace.shared.frontmostApplication?.processIdentifier == sample.processIdentifier else { exit(2) }
let rows = CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],0) as? [[String:Any]] ?? []
guard rows.contains(where: { $0["kCGWindowOwnerPID"] as? Int32 == sample.processIdentifier &&
    $0["kCGWindowNumber"] as? Int == Int(args[3]) && ($0["kCGWindowName"] as? String ?? "").hasPrefix("Matrix417 Web Ready417") }) else { exit(3) }
if !source.activate(options:[]) { exit(4) }
