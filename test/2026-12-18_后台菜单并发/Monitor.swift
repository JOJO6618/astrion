import AppKit

// Sample only focus ownership and window layers. Never collect input or window titles.
_ = NSApplication.shared
let f = Int32(CommandLine.arguments[1])!, target = Int32(CommandLine.arguments[2])!
let window = Int(CommandLine.arguments[3])!
let symbols = UnsafeMutableRawPointer(bitPattern: -2)
typealias Reader = @convention(c) (UnsafeMutableRawPointer, UnsafeMutableRawPointer) -> Int32
typealias Resolve = @convention(c) (UnsafeRawPointer, UnsafeMutablePointer<Int32>) -> Int32
let readOwner = dlsym(symbols,"SLPSGetKeyFocusProcess").map { unsafeBitCast($0,to:Reader.self) }
let lookup = dlsym(symbols,"GetProcessPID").map { unsafeBitCast($0,to:Resolve.self) }
func owner() -> Int32 {
    var psn: UInt64 = 0, aux: UInt64 = 0, pid: Int32 = 0
    guard readOwner?(&psn,&aux) == 0, psn != 0, lookup?(&psn,&pid) == 0 else { return -1 }
    return pid
}
struct Meter {
    var samples = 0, other = 0, unknown = 0, onTarget = 0, changes = 0
    var previous: UInt64 = 0, gap: UInt64 = 0, began: UInt64 = 0, longest: UInt64 = 0
    var last = f
    mutating func sample(_ p: Int32) {
        let now = DispatchTime.now().uptimeNanoseconds
        if previous != 0 { gap = max(gap, now-previous) }
        previous = now
        samples += 1
        if p == target { onTarget += 1 } else if p <= 0 { unknown += 1 } else if p != f { other += 1 }
        if p != last { changes += 1 }
        if p != f && last == f { began = now }
        if began != 0 { longest = max(longest,now-began) }
        if p == f { began = 0 }
        last = p
    }
}
func extraWindows() -> [Int:Int] {
    let rows = CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],0) as? [[String:Any]] ?? []
    var result = [Int:Int]()
    for row in rows where row["kCGWindowOwnerPID"] as? Int32 == target {
        guard let id = row["kCGWindowNumber"] as? Int, id != window,
              let layer = row["kCGWindowLayer"] as? Int, layer >= 0, layer != 25,
              let b = row["kCGWindowBounds"] as? [String:Any], let r = CGRect(dictionaryRepresentation:b as CFDictionary),
              r.width > 5, r.height > 5, (row["kCGWindowAlpha"] as? Double ?? 1) > 0 else { continue }
        result[id] = layer
    }
    return result
}
let baseline = Set(extraWindows().keys)
var stats = Meter(), layers = [Int](), peak = 0, counts = 0, seen = Set<Int>()
let lock = NSLock()
let limit = DispatchTime.now().uptimeNanoseconds + 55_000_000_000
DispatchQueue.global(qos:.userInitiated).async {
    while DispatchTime.now().uptimeNanoseconds < limit {
        let p = owner()
        lock.lock(); stats.sample(p); lock.unlock()
        usleep(550)
    }
    exit(0)
}
func scan() {
    let current = extraWindows().filter { !baseline.contains($0.key) }.values.sorted()
    lock.lock(); layers = current; peak = max(peak,current.filter { $0 == 101 }.count)
    counts += 1; seen.formUnion(current); lock.unlock()
}
DispatchQueue.global(qos:.utility).async {
    while true { autoreleasepool { scan() }; usleep(11000) }
}
func reply(_ reset: Bool) {
    scan()
    let p = owner()
    lock.lock()
    if reset { stats = Meter(); peak = 0; counts = 0; seen.removeAll() }
    stats.sample(p)
    let row: [String:Any] = ["key":p == f,"target":stats.onTarget,"other":stats.other,"unknown":stats.unknown,
        "samples":stats.samples,"changes":stats.changes,"us":stats.longest/1000,"gap":stats.gap/1000,
        "layers":layers,"seen":seen.sorted(),"peak":peak,"scans":counts]
    lock.unlock()
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject:row) + Data([10]))
}
reply(true)
while let line = readLine() { reply(line == "reset") }
