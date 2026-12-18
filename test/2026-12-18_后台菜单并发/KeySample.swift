import AppKit

// Resolve both process serial numbers once. No event tap, window list or title lookup.
_ = NSApplication.shared
let symbols = UnsafeMutableRawPointer(bitPattern: -2)
typealias Resolve = @convention(c) (Int32, UnsafeMutableRawPointer) -> Int32
typealias Read = @convention(c) (UnsafeMutableRawPointer, UnsafeMutableRawPointer) -> Int32
guard let resolveSymbol = dlsym(symbols, "GetProcessForPID"),
      let readSymbol = dlsym(symbols, "SLPSGetKeyFocusProcess") else { exit(2) }
let resolve = unsafeBitCast(resolveSymbol, to: Resolve.self)
let readFocus = unsafeBitCast(readSymbol, to: Read.self)
func serial(_ index: Int) -> UInt64 {
    var s: UInt64 = 0
    guard let pid = Int32(CommandLine.arguments[index]), resolve(pid, &s) == 0, s != 0 else { exit(3) }
    return s
}
let front = serial(1), target = serial(2)
guard front != target else { exit(4) }
func tick() -> UInt64 { DispatchTime.now().uptimeNanoseconds }
struct Record {
    var samples = 0, onTarget = 0, other = 0, unknown = 0, changes = 0
    var last = front
    var previous: UInt64 = 0, previousStart: UInt64 = 0, gap: UInt64 = 0
    var first: UInt64 = 0, before: UInt64 = 0, lastAway: UInt64 = 0
    var longest: UInt64 = 0, lower: UInt64 = 0, upper: UInt64 = 0, edgeGap: UInt64 = 0
    mutating func sample() {
        var owner: UInt64 = 0, aux: UInt64 = 0
        let start = tick()
        if readFocus(&owner, &aux) != 0 { owner = 0 }
        let now = tick()
        if previous > 0 { gap = max(gap, now - previous) }
        samples += 1
        if owner == target { onTarget += 1 }
        else if owner == 0 { unknown += 1 }
        else if owner != front { other += 1 }
        if owner != last { changes += 1 }
        if owner != front {
            if first == 0 {
                first = now
                before = previousStart == 0 ? start : previousStart
            }
            lastAway = start
        } else if first != 0 {
            // Conservative bracket for the observed sequence, conditional on no
            // unobserved extra transitions between adjacent samples.
            if now - first > longest {
                longest = now - first
                lower = max(first, lastAway) - first
                upper = now - before
                edgeGap = max(first - before, now - lastAway)
            }
            first = 0
        }
        previousStart = start
        previous = now
        last = owner
    }
}
let lock = NSLock()
var record = Record()
let limit = tick() + 40_000_000_000
Thread.detachNewThread {
    Thread.current.qualityOfService = .userInteractive
    while tick() < limit {
        lock.lock(); record.sample(); lock.unlock()
        usleep(450)
    }
    exit(0)
}
func report(_ reset: Bool) {
    lock.lock()
    if reset { record = Record() }
    record.sample()
    let r = record
    lock.unlock()
    let row: [String: Any] = ["samples": r.samples, "target": r.onTarget, "other": r.other,
        "unknown": r.unknown, "key": r.last == front, "changes": r.changes,
        "us": r.longest / 1000, "lower": r.lower / 1000, "upper": (r.upper + 999) / 1000,
        "gap": r.gap / 1000, "edgeGap": r.edgeGap / 1000]
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: row) + Data([10]))
}
report(true)
while let line = readLine() { report(line == "reset") }
