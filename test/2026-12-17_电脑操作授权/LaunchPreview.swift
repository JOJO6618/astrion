import AppKit
import Foundation

// Launch via the same service as Finder so tccd evaluates the preview's own
// bundle. Only the newly created, isolated preview is eligible for termination.
@main struct LaunchPreview {
    @MainActor static func main() async throws {
        let file = URL(fileURLWithPath: CommandLine.arguments[1]).resolvingSymlinksInPath()
        let root = URL(fileURLWithPath: CommandLine.arguments[2]).resolvingSymlinksInPath()
        let bundle = "com.astrion.computeruse"
        guard Bundle(url: file)?.bundleIdentifier == bundle,
              NSRunningApplication.runningApplications(withBundleIdentifier: bundle).isEmpty,
              root.lastPathComponent.hasPrefix("cu-launch-"),
              !FileManager.default.fileExists(atPath: root.appendingPathComponent("profile").path)
        else { fputs("Refusing non-preview or existing profile\n", stderr); exit(2) }
        let options = NSWorkspace.OpenConfiguration()
        options.createsNewApplicationInstance = true
        options.activates = false
        options.addsToRecentItems = false
        let home = root.appendingPathComponent("home")
        options.environment = ["ASTRION_COMPUTER_PREVIEW_ROOT": root.path, "HOME": home.path, "SHELL": "/bin/sh",
                               "ASTRION_DESKTOP_INITIAL_WORKSPACE": home.appendingPathComponent("Astrion/Default").path]
        options.arguments = ["--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0"]
        let launched = try await NSWorkspace.shared.openApplication(at: file, configuration: options)
        guard launched.bundleIdentifier == bundle, launched.bundleURL?.resolvingSymlinksInPath().path == file.path
        else { fputs("Unexpected application\n", stderr); exit(3) }
        print("preview pid \(launched.processIdentifier)")
        fflush(stdout)
        _ = await Task.detached { readLine() }.value
        guard !launched.isTerminated else { return }
        _ = launched.terminate()
        for _ in 0..<100 {
            if launched.isTerminated { return }
            try await Task.sleep(nanoseconds: 100_000_000)
        }
        fputs("Isolated preview still running\n", stderr)
        exit(4)
    }
}
