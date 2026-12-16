import Foundation

@main struct Regression {
    static func main() {
        var t = Transcript()
        var checks = 0
        func expect(_ expected: String, line: UInt = #line) {
            precondition(t.text == expected, "line \(line): \(t.text) != \(expected)")
            checks += 1
        }
        // Real zh-CN sequence, including placeholder time ranges and delayed utterance metadata.
        t.update("先检查", start: 0, end: 0.02, at: 1.3)
        t.update("先检查后端", start: 0, end: 0.03, at: 1.8)
        t.update("先检查后端", start: 0, end: 1.44, settled: true, at: 3.45)
        expect("先检查后端")
        t.update("暂", start: 0, end: 0.01, at: 5.4)
        expect("先检查后端，暂")
        t.update("暂时不要修改代码", start: 0, end: 0.04, at: 6.85)
        t.update("暂时不要修改代码", start: 4.56, end: 6.48, settled: true, at: 8.5)
        expect("先检查后端，暂时不要修改代码")
        t.update("最后", start: 0, end: 0.01, at: 9.95)
        t.update("最后检查前端", start: 9.12, end: 10.83, settled: true, final: true, at: 10.82)
        expect("先检查后端，暂时不要修改代码，最后检查前端")
        t.update("", final: true, at: 11)
        expect("先检查后端，暂时不要修改代码，最后检查前端")
        t = Transcript()
        expect("")
        t.update("瑞斯特", at: 0.5)
        t.update("Rust", at: 0.8)
        t.update("Rust 后端", at: 1.2)
        expect("Rust 后端")
        t.update("Rust 后端，检查一下。", final: true, at: 3.9)
        expect("Rust 后端，检查一下。")
        t = Transcript()
        t.update("hello", at: 0.1)
        t.update("world", at: 3)
        expect("hello world")
        t.update("Hello, world!", final: true, at: 3.4)
        expect("Hello, world!")
        t = Transcript()
        t.update("开始", start: 0, end: 1, settled: true, at: 1.9)
        t.update("开", start: 0, end: 0.01, at: 2.1)
        t.update("开始", start: 2, end: 3, settled: true, at: 3.6)
        t.update("开始", start: 2, end: 3, settled: true, final: true, at: 3.7)
        expect("开始，开始")
        t = Transcript()
        t.observe(rms: 0.1, at: 0.2)
        t.update("已经完成。", at: 1)
        t.observe(rms: 0.12, at: 1.4)
        t.update("下一个", at: 1.5)
        expect("已经完成。下一个")
        print("Transcript assertions passed: \(checks)")
    }
}
