import AppKit

// Observe process ownership only. No keystroke or pointer data is captured.
_ = NSApplication.shared // Establish a WindowServer connection before querying focus.
let symbols = UnsafeMutableRawPointer(bitPattern: -2)
typealias ReadOwner = @convention(c) (UnsafeMutableRawPointer, UnsafeMutableRawPointer) -> Int32
typealias Resolve = @convention(c) (UnsafeRawPointer, UnsafeMutablePointer<Int32>) -> Int32
let readOwner = dlsym(symbols, "SLPSGetKeyFocusProcess").map { unsafeBitCast($0, to: ReadOwner.self) }
let resolve = dlsym(symbols, "GetProcessPID").map { unsafeBitCast($0, to: Resolve.self) }
let expected = Int32(CommandLine.arguments[1])!, target = Int32(CommandLine.arguments[2])!
func owner() -> Int32 {
    var psn: UInt64 = 0, second: UInt64 = 0, pid: Int32 = 0
    guard readOwner?(&psn, &second) == 0, psn != 0, resolve?(&psn, &pid) == 0 else { return -1 }
    return pid
}
var samples = 0, changes = 0, targetSamples = 0, unknown = 0, other = 0
var last = expected, start: UInt64 = 0, longest: UInt64 = 0, largestGap: UInt64 = 0, previous: UInt64 = 0
func sample() {
    let current = owner(), t = DispatchTime.now().uptimeNanoseconds
    if previous != 0 { largestGap = max(largestGap, t - previous) }
    previous = t
    samples += 1
    if current != last { changes += 1 }
    if current == target { targetSamples += 1 }
    else if current <= 0 { unknown += 1 }
    else if current != expected { other += 1 }
    if current != expected && last == expected { start = t }
    if start != 0 { longest = max(longest, t - start) }
    if current == expected { start = 0 }
    last = current
}
func summary() {
    sample()
    let state: [String: Any] = ["samples":samples, "switches":changes, "target":targetSamples,
        "other":other, "unknown":unknown, "okNow":last == expected,
        "longestUs":longest / 1000, "maxGapUs":largestGap / 1000]
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: state) + Data([10]))
}
summary()
let timer = DispatchSource.makeTimerSource(flags: .strict, queue: .main)
timer.schedule(deadline: .now(), repeating: .microseconds(700), leeway: .microseconds(40))
timer.setEventHandler { sample() }
timer.resume()
DispatchQueue.global().async {
    while let cmd = readLine() {
        DispatchQueue.main.async {
            if cmd == "reset" {
                samples = 0; changes = 0; targetSamples = 0; other = 0; unknown = 0
                start = 0; longest = 0; previous = 0; largestGap = 0; last = expected
            }
            summary()
        }
    }
    exit(0)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 45) { exit(0) }
RunLoop.main.run()
