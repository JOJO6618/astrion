// Offline regression probe. The bundle contains only a synthetic fixture, never a microphone input.
import AVFoundation
import AppKit
import Speech
import os

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
var transcript = Transcript()

let log = Logger(subsystem: "com.cyjai.astrion.speechpausecheck", category: "synthetic")
func report(_ text: String) { log.notice("\(text, privacy: .public)") }
let file = try AVAudioFile(forReading: Bundle.main.url(forResource: "sample", withExtension: "aiff")!)
let rate = file.processingFormat.sampleRate
let speech = SFSpeechRecognizer(locale: Locale(identifier: "zh-CN"))!
guard speech.supportsOnDeviceRecognition else { report("No local model"); exit(2) }
let request = SFSpeechAudioBufferRecognitionRequest()
request.requiresOnDeviceRecognition = true
request.shouldReportPartialResults = true
request.addsPunctuation = true
request.taskHint = .dictation
var task: SFSpeechRecognitionTask?
var timer: Timer?
var elapsed = 0.0
func run() {
    task = speech.recognitionTask(with: request) { result, error in
        if let r = result {
            let raw = r.bestTranscription.formattedString
            let merged = transcript.consume(r, at: elapsed)
            let text = "\(raw) → \(merged)"
            let spans = r.bestTranscription.segments
            let first = spans.first?.timestamp ?? -1
            let end = spans.last.map { $0.timestamp + $0.duration } ?? -1
            report(String(format: "%.2f %@ range=%.2f..%.2f meta=%d conf=%.2f %@", elapsed, r.isFinal ? "final" : "part", first, end, r.speechRecognitionMetadata != nil ? 1 : 0, spans.first?.confidence ?? 0, text))
            if r.isFinal { exit(0) }
        }
        if let error = error { report(error.localizedDescription); exit(3) }
    }
    let frames = AVAudioFrameCount(rate / 20)
    timer = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { tick in
        let remaining = file.length - file.framePosition
        if remaining <= 0 { tick.invalidate(); request.endAudio(); return }
        let size = min(frames, AVAudioFrameCount(remaining))
        let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: size)!
        do { try file.read(into: buffer, frameCount: size) }
        catch { report("Read failed at \(elapsed) seconds: \(error)"); exit(6) }
        if buffer.frameLength == 0 { tick.invalidate(); request.endAudio(); return }
        elapsed += Double(buffer.frameLength) / rate
        if let channel = buffer.floatChannelData?[0] {
            transcript.observe(rms: inputRMS(channel, count: Int(buffer.frameLength)), at: elapsed)
        }
        request.append(buffer)
    }
}
DispatchQueue.main.async {
    app.activate(ignoringOtherApps: true)
    report("Speech authorization \(SFSpeechRecognizer.authorizationStatus().rawValue)")
    SFSpeechRecognizer.requestAuthorization { status in
        guard status == .authorized else { report("Speech access unavailable \(status.rawValue)"); exit(4) }
        DispatchQueue.main.async { report("Starting local replay"); run() }
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + Double(file.length) / rate + 22) {
    report("Timed out after \(elapsed) seconds of audio")
    exit(5)
}
app.run()
