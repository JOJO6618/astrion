import AppKit
import AVFoundation
import Speech

@_silgen_name("astrion_speech_emit") private func sendEvent(_ json: UnsafePointer<CChar>)
private typealias Packet = [String: Any]
private func encode(_ packet: Packet) -> String {
    guard let data = try? JSONSerialization.data(withJSONObject: packet) else { return "{}" }
    return String(decoding: data, as: UTF8.self)
}
private func emit(_ packet: Packet) { encode(packet).withCString { sendEvent($0) } }

// All mutable state is main-thread confined. The tap retains only its own audio request.
private final class Dictation {
    private var owner: String?
    private var engine: AVAudioEngine?
    private var deviceObserver: NSObjectProtocol?
    private var recognizer: SFSpeechRecognizer?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var deadline: DispatchWorkItem?
    private var transcript = Transcript()
    private var finishing = false
    private var monitor: Any?
    private var fnDown = false
    private lazy var languages = SFSpeechRecognizer.supportedLocales().map { $0.identifier.replacingOccurrences(of: "_", with: "-") }.sorted()
    private var systemLanguage: String {
        let preferred = Locale.preferredLanguages + [Locale.current.identifier]
        for id in preferred {
            let locale = Locale(identifier: id)
            guard let language = locale.languageCode else { continue }
            if let region = locale.regionCode, languages.contains("\(language)-\(region)") { return "\(language)-\(region)" }
            if language == "zh" { return id.contains("Hant") ? "zh-TW" : "zh-CN" }
            if language == "en" { return "en-US" }
            if let match = languages.first(where: { $0.hasPrefix(language + "-") }) { return match }
        }
        return languages.first ?? ""
    }
    private var usageDeclared: Bool {
        ["NSSpeechRecognitionUsageDescription", "NSMicrophoneUsageDescription"].allSatisfy {
            (Bundle.main.object(forInfoDictionaryKey: $0) as? String)?.isEmpty == false
        }
    }
    private func installKeys() {
        guard monitor == nil else { return }
        // Application-local flags only. Arrow keys also carry .function, but have a different keyCode.
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.flagsChanged, .keyDown]) { [weak self] event in
            guard let self = self else { return event }
            if event.type == .flagsChanged && event.keyCode == 63 {
                let down = event.modifierFlags.contains(.function)
                if down != self.fnDown {
                    self.fnDown = down
                    emit(["type": down ? "fn-down" : "fn-up"])
                }
            } else if self.fnDown {
                self.fnDown = false
                emit(["type": "fn-interrupt"])
            }
            return event
        }
    }
    func handle(_ packet: Packet) -> Packet {
        let id = packet["id"] as? String ?? ""
        let language = packet["language"] as? String ?? ""
        let locale = language.isEmpty ? systemLanguage : language
        switch packet["type"] as? String {
        case "init": installKeys()
        case "info":
            let local = SFSpeechRecognizer(locale: Locale(identifier: locale))?.supportsOnDeviceRecognition ?? false
            return ["languages": languages, "system": systemLanguage, "local": local, "declared": usageDeclared,
                    "speech": SFSpeechRecognizer.authorizationStatus().rawValue,
                    "microphone": AVCaptureDevice.authorizationStatus(for: .audio).rawValue]
        case "authorize":
            guard usageDeclared else { return ["error": "usage"] }
            guard owner == nil, !id.isEmpty else { return ["error": "busy"] }
            // Explicit settings request for one service only. Never start an audio session here.
            let done = {
                DispatchQueue.main.async { emit(["type": "permission-result", "id": id]) }
            }
            switch packet["service"] as? String {
            case "speech" where SFSpeechRecognizer.authorizationStatus() == .notDetermined:
                SFSpeechRecognizer.requestAuthorization { _ in done() }
            case "microphone" where AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined:
                AVCaptureDevice.requestAccess(for: .audio) { _ in done() }
            default: done()
            }
        case "start":
            guard usageDeclared else { return ["error": "usage"] }
            guard owner == nil, !id.isEmpty else { return ["error": "busy"] }
            guard languages.contains(locale) else { return ["error": "language"] }
            let local = packet["local"] as? Bool ?? true
            owner = id
            SFSpeechRecognizer.requestAuthorization { [weak self] status in
                DispatchQueue.main.async {
                    guard let self = self, self.owner == id else { return }
                    guard status == .authorized else { return self.fail("speech") }
                    AVCaptureDevice.requestAccess(for: .audio) { allowed in
                        DispatchQueue.main.async {
                            guard self.owner == id else { return }
                            guard allowed else { return self.fail("microphone") }
                            self.listen(id: id, locale: locale, local: local)
                        }
                    }
                }
            }
        case "stop": if owner == id { stop() }
        case "cancel": if owner == id { reset() }
        case "blur": fnDown = false
        default: return ["error": "unavailable"]
        }
        return [:]
    }
    private func listen(id: String, locale: String, local: Bool) {
        guard let speech = SFSpeechRecognizer(locale: Locale(identifier: locale)) else { return fail("language") }
        guard !local || speech.supportsOnDeviceRecognition else { return fail("offline") }
        guard speech.isAvailable else { return fail("unavailable") }
        let audio = AVAudioEngine()
        let req = SFSpeechAudioBufferRecognitionRequest()
        req.requiresOnDeviceRecognition = local
        req.shouldReportPartialResults = true
        req.taskHint = .dictation
        if #available(macOS 13, *) { req.addsPunctuation = true }
        recognizer = speech
        request = req
        engine = audio
        task = speech.recognitionTask(with: req) { [weak self] result, error in
            DispatchQueue.main.async {
                guard let self = self, self.owner == id else { return }
                if let result = result {
                    let text = self.transcript.consume(result, at: ProcessInfo.processInfo.systemUptime)
                    if result.isFinal {
                        self.reset()
                        emit(["type": "final", "id": id, "text": text])
                        return
                    }
                    emit(["type": "partial", "id": id, "text": text])
                }
                if let e = error as NSError? { self.fail(e.code == 1110 ? "silent" : "unavailable") }
            }
        }
        let started = AstrionStartAudio(audio) { [weak self] buffer, _ in
            req.append(buffer)
            guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return }
            let rms = inputRMS(samples, count: Int(buffer.frameLength))
            let now = ProcessInfo.processInfo.systemUptime
            DispatchQueue.main.async {
                guard let self = self, self.owner == id, !self.finishing else { return }
                self.transcript.observe(rms: rms, at: now)
                emit(["type": "level", "id": id, "value": min(1, sqrt(rms * 4))])
            }
        }
        guard started else { return fail("device") }
        deviceObserver = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: audio, queue: .main
        ) { [weak self] _ in
            guard let self = self, self.owner == id, !self.finishing else { return }
            self.fail("device")
        }
        emit(["type": "listening", "id": id])
        schedule(60, id: id) { $0.stop() }
    }
    private func schedule(_ delay: Double, id: String, action: @escaping (Dictation) -> Void) {
        deadline?.cancel()
        let item = DispatchWorkItem { [weak self] in
            guard let self = self, self.owner == id else { return }
            action(self)
        }
        deadline = item
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: item)
    }
    private func releaseMic() {
        guard let audio = engine else { return }
        if let deviceObserver { NotificationCenter.default.removeObserver(deviceObserver) }
        deviceObserver = nil
        AstrionStopAudio(audio)
        engine = nil
        request?.endAudio()
    }
    private func stop() {
        guard let id = owner, !finishing else { return }
        guard engine != nil else { reset(); emit(["id": id, "type": "cancelled"]); return }
        finishing = true
        releaseMic()
        emit(["type": "finishing", "id": id])
        schedule(12, id: id) { $0.fail("timeout") }
    }
    private func fail(_ code: String) {
        guard let id = owner else { return }
        let text = transcript.text
        reset()
        emit(["type": "error", "id": id, "code": code, "text": text])
    }
    func reset() {
        owner = nil
        deadline?.cancel()
        deadline = nil
        releaseMic()
        task?.cancel()
        task = nil
        request = nil
        recognizer = nil
        transcript = Transcript()
        finishing = false
    }
    func close() {
        reset()
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}

private let dictation = Dictation()
@_cdecl("astrion_speech_request")
func speechRequest(_ json: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
    guard Thread.isMainThread, let packet = try? JSONSerialization.jsonObject(with: Data(String(cString: json).utf8)) as? Packet
    else { return strdup("{\"error\":\"unavailable\"}") }
    return strdup(encode(dictation.handle(packet)))
}
@_cdecl("astrion_speech_close")
func closeSpeech() { dictation.close() }
