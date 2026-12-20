// Isolated geometry and bundle tests. No requests to a desktop, no native input.
import AppKit

typealias Object = [String: Any]
struct Stop: Error { let code: String; init(_ code: String) { self.code = code } }
func hit(_ point: CGPoint, _ id: UInt32) -> Bool { fatalError("No real window probes") }
func instance(_ app: NSRunningApplication) -> String { fatalError("No real process probes") }
func send(_ row: Object) { fatalError("No native input") }

private func rejects(_ expected: String, _ check: () throws -> Void) {
    do { try check(); fatalError("Expected \(expected)") }
    catch let error as Stop { precondition(error.code == expected) }
    catch { fatalError("Unexpected error \(error)") }
}

@main enum NativeChecks {
    static func main() throws {
        let args: Object = ["from": ["x": -120.0, "y": 4.0], "x": 0.0, "y": 40.0,
                            "motion_ms": 175, "hover_ms": 5000]
        let path = try PointerPath(args)
        precondition(path.steps == 12 && path.point(12) == path.to && path.dwell == 5000)
        let first = try path.first { $0.x > -60 || $0.x < -80 }
        precondition(first == 7)
        rejects("window_occluded") { _ = try path.first { $0.x != 0 } }
        var instant = args
        instant["motion_ms"] = 0
        let single = try PointerPath(instant)
        precondition(single.steps == 1 && single.point(1) == path.to)
        instant["hover_ms"] = 5001
        rejects("invalid_hover_option") { _ = try PointerPath(instant) }
        try PointerPath.checkUser(path.from, expected: path.from, pressed: false)
        rejects("pointer_changed") { try PointerPath.checkUser(path.to, expected: path.from, pressed: false) }
        rejects("button_down") { try PointerPath.checkUser(path.from, expected: path.from, pressed: true) }
        print("Native path, interruption and dwell OK")

        let files = FileManager.default
        let root = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? files.removeItem(at: root) }
        let bundle = root.appendingPathComponent("Tools/Example.app")
        let contents = bundle.appendingPathComponent("Contents")
        let bin = contents.appendingPathComponent("MacOS/ExampleBinary")
        try files.createDirectory(at: bin.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("fixture only".utf8).write(to: bin)
        try files.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        let info = ["CFBundleName":"Example", "CFBundleIdentifier":"org.astrion.fixture",
                    "CFBundleExecutable":"ExampleBinary", "CFBundlePackageType":"APPL",
                    "CFBundleShortVersionString":"3", "CFBundleDevelopmentRegion":"en"]
        try PropertyListSerialization.data(fromPropertyList: info, format: .xml, options: 0)
            .write(to: contents.appendingPathComponent("Info.plist"))
        for (locale, name) in [("zh-Hans", "示例应用"), ("en", "Demo App")] {
            let folder = contents.appendingPathComponent("Resources/\(locale).lproj")
            try files.createDirectory(at: folder, withIntermediateDirectories: true)
            try PropertyListSerialization.data(fromPropertyList: ["CFBundleDisplayName": name], format: .xml, options: 0)
                .write(to: folder.appendingPathComponent("InfoPlist.strings"))
        }
        guard let entry = MacApplications.entry(bundle, host: { _ in false }),
              let aliases = entry["aliases"] as? [String] else { fatalError("Fixture was not discovered") }
        precondition(aliases.contains("示例应用") && aliases.contains("Demo App") && aliases.contains("ExampleBinary"))
        precondition(entry["file_id"] as? String == MacApplications.identity(bundle))
        precondition(MacApplications.entry(bundle, host: { _ in true }) == nil)
        precondition(MacApplications.entry(bin, host: { _ in false }) == nil)
        print("Native localized bundle, identity and host exclusion OK")
    }
}
