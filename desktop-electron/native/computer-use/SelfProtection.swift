import AppKit

// Each helper is spawned directly by the Electron main process. Only that
// process supplies the PID snapshot, outside the model's request payload.
struct HostProcesses {
    let pids: Set<pid_t>

    init(parent: pid_t, helper: pid_t, snapshot: String) {
        var owners = Set(snapshot.split(separator: ",").compactMap { pid_t($0) }.filter { $0 > 1 })
        if parent > 1 { owners.insert(parent) }
        owners.insert(helper)
        pids = owners
    }

    func contains(_ pid: pid_t) -> Bool { pids.contains(pid) }
}

enum AstrionIdentity {
    static let parent = getppid()
    static let processes = HostProcesses(parent: parent, helper: getpid(),
        snapshot: ProcessInfo.processInfo.environment["ASTRION_CU_HOST_PIDS"] ?? "")
    static let container = NSRunningApplication(processIdentifier: parent)?.bundleURL?.resolvingSymlinksInPath()

    static func protected(pid: pid_t) -> Bool {
        if processes.contains(pid) { return true }
        // Also catch a native helper started after the snapshot. A sibling
        // instance or its helper can have an identical path, so require the
        // owning parent as well. Never claim another application main process.
        guard pid > 1, let owner = container,
              let application = NSRunningApplication(processIdentifier: pid),
              let executable = application.executableURL?.resolvingSymlinksInPath(),
              executable.path.hasPrefix(owner.path + "/Contents/"),
              application.bundleURL?.resolvingSymlinksInPath().path != owner.path else { return false }
        var keys = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
        var info = kinfo_proc(), size = MemoryLayout<kinfo_proc>.stride
        guard sysctl(&keys, 4, &info, &size, nil, 0) == 0, size > 0 else { return false }
        return processes.contains(info.kp_eproc.e_ppid)
    }

    // LaunchServices has no target PID here and may activate the current app
    // through its single-instance lock. Running peers are addressed by PID.
    static func launchTargetsHost(_ url: URL) -> Bool {
        guard let container else { return false }
        return url.resolvingSymlinksInPath().path == container.path
    }
}
