import AppKit
import Foundation

// LaunchServices can resolve several copies of a bundle. Keep their canonical
// paths distinct. A matching name is a search hint, never an execution target.
enum MacApplications {
    static let files = FileManager.default

    static func identity(_ url: URL) -> String? {
        guard let attrs = try? files.attributesOfItem(atPath: url.path),
              let dev = attrs[.systemNumber] as? NSNumber,
              let ino = attrs[.systemFileNumber] as? NSNumber else { return nil }
        return "\(dev):\(ino)"
    }

    static func entry(_ candidate: URL, host: (URL) -> Bool = AstrionIdentity.launchTargetsHost) -> Object? {
        guard candidate.isFileURL else { return nil }
        let url = candidate.resolvingSymlinksInPath().standardizedFileURL
        guard url.pathExtension.lowercased() == "app", !url.path.contains(".app/"),
              !url.pathComponents.contains(".Trash"), !url.pathComponents.contains(".Trashes"),
              !host(url), let app = Bundle(url: url), let id = app.bundleIdentifier, !id.isEmpty,
              let executable = app.executableURL?.resolvingSymlinksInPath(),
              executable.path.hasPrefix(url.path + "/"), files.isExecutableFile(atPath: executable.path),
              let fileID = identity(url), let exeID = identity(executable) else { return nil }
        let baseName = url.deletingPathExtension().lastPathComponent
        let name = app.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ??
            app.object(forInfoDictionaryKey: "CFBundleName") as? String ?? baseName
        var aliases: Set<String> = [name, baseName, executable.lastPathComponent, id]
        for key in ["CFBundleName", "CFBundleDisplayName"] {
            if let text = app.infoDictionary?[key] as? String { aliases.insert(text) }
        }
        // Load translations without changing the UI locale or running app code.
        for locale in app.localizations where locale.hasPrefix("zh") || locale.hasPrefix("en") || locale == "Base" {
            guard let path = app.url(forResource: "InfoPlist", withExtension: "strings", subdirectory: nil, localization: locale),
                  let values = NSDictionary(contentsOf: path) else { continue }
            for key in ["CFBundleName", "CFBundleDisplayName"] {
                if let text = values[key] as? String { aliases.insert(text) }
            }
        }
        return ["bundle": id, "path": url.path, "name": name,
                "aliases": aliases.sorted(), "version": app.infoDictionary?["CFBundleShortVersionString"] as? String ?? "",
                "file_id": fileID, "executable": executable.path, "exe_id": exeID]
    }

    static func resolve(_ args: Object) throws -> Object {
        guard let id = args["bundle"] as? String, !id.isEmpty else { throw Stop("application_not_found") }
        let url: URL
        if let path = args["path"] as? String {
            guard path.hasPrefix("/"), args["file_id"] != nil, args["exe_id"] != nil else { throw Stop("application_changed") }
            url = URL(fileURLWithPath: path)
        } else {
            guard let found = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id) else { throw Stop("application_not_found") }
            url = found
        }
        guard !AstrionIdentity.launchTargetsHost(url) else { throw Stop("self_window") }
        guard let record = entry(url), record["bundle"] as? String == id else { throw Stop("application_changed") }
        if args["path"] != nil {
            for key in ["path", "file_id", "exe_id"] where args[key] as? String != record[key] as? String {
                throw Stop("application_changed")
            }
        }
        return record
    }

    static func catalog() -> Object {
        var locations: [URL: Set<String>] = [:]
        var errors = Set<String>()
        func add(_ url: URL, _ source: String) {
            guard url.isFileURL, url.pathExtension.lowercased() == "app" else { return }
            locations[url.resolvingSymlinksInPath().standardizedFileURL, default: []].insert(source)
        }
        for dir in ["/Applications", "/System/Applications", NSHomeDirectory() + "/Applications"] {
            guard files.fileExists(atPath: dir) else { continue }
            guard let entries = files.enumerator(at: URL(fileURLWithPath: dir), includingPropertiesForKeys: nil,
                options: [.skipsHiddenFiles, .skipsPackageDescendants], errorHandler: { _, _ in
                    errors.insert("applications_incomplete"); return true
                }) else { errors.insert("applications_incomplete"); continue }
            for case let url as URL in entries {
                add(url, "applications")
                if entries.level >= 5 || url.pathExtension.lowercased() == "app" { entries.skipDescendants() }
            }
        }
        for app in NSWorkspace.shared.runningApplications {
            if let url = app.bundleURL { add(url, "running") }
        }
        let query = NSMetadataQuery()
        query.searchScopes = [NSMetadataQueryLocalComputerScope]
        query.predicate = NSPredicate(format: "kMDItemContentType == %@", "com.apple.application-bundle")
        if query.start() {
            let until = ProcessInfo.processInfo.systemUptime + 2
            while query.isGathering && ProcessInfo.processInfo.systemUptime < until {
                RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.025))
            }
            if query.isGathering { errors.insert("spotlight_timeout") }
            query.disableUpdates()
            for case let item as NSMetadataItem in query.results {
                if let path = item.value(forAttribute: NSMetadataItemPathKey) as? String {
                    add(URL(fileURLWithPath: path), "spotlight")
                }
            }
            query.stop()
        } else { errors.insert("spotlight_unavailable") }
        let identifiers = Set(locations.keys.compactMap { Bundle(url: $0)?.bundleIdentifier })
        for id in identifiers {
            for url in NSWorkspace.shared.urlsForApplications(withBundleIdentifier: id) { add(url, "launch_services") }
        }
        let rows: [Object] = locations.compactMap { url, sources in
            guard var row = entry(url) else { return nil }
            row["sources"] = sources.sorted()
            return row
        }
        return ["installed": rows, "errors": errors.sorted()]
    }
}

// Process ancestry is evidence for a possible handoff only. Record start times
// to avoid assigning a late window to an unrelated process that reused a PID.
func processEvidence(_ pid: pid_t) -> Object {
    var chain: [Object] = [], current = pid, seen = Set<pid_t>()
    var result: Object = [:]
    for depth in 0...8 {
        guard current > 1, seen.insert(current).inserted else { break }
        var keys = [CTL_KERN, KERN_PROC, KERN_PROC_PID, current]
        var proc = kinfo_proc(), size = MemoryLayout<kinfo_proc>.stride
        guard sysctl(&keys, 4, &proc, &size, nil, 0) == 0, size > 0 else { break }
        let time = proc.kp_proc.p_starttime
        let ms = Int64(time.tv_sec) * 1000 + Int64(time.tv_usec) / 1000
        if depth == 0 { result["started_ms"] = ms }
        else { chain.append(["pid": current, "started_ms": ms]) }
        current = proc.kp_eproc.e_ppid
    }
    result["ancestors"] = chain
    return result
}
