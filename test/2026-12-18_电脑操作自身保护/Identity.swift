import Foundation

// Synthetic main processes and their assistants may run the exact same bundle.
// This test never enumerates actual windows or captures the desktop.
@main
struct IdentityTest {
    static func main() {
        let a = HostProcesses(parent: 101, helper: 102, snapshot: "101,103,104,104,0,-1,x,")
        let b = HostProcesses(parent: 201, helper: 202, snapshot: "201,203,204")
        precondition(a.pids == [101, 102, 103, 104])
        precondition(b.pids == [201, 202, 203, 204])
        for pid in a.pids { precondition(!b.contains(pid)) }
        for pid in b.pids { precondition(!a.contains(pid)) }
        let refreshed = HostProcesses(parent: 101, helper: 105, snapshot: "103")
        precondition(!refreshed.contains(104))
        precondition(refreshed.contains(103))
        precondition(AstrionIdentity.protected(pid: getppid()))
        precondition(AstrionIdentity.protected(pid: getpid()))
    }
}
