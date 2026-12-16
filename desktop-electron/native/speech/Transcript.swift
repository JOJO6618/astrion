import Foundation
import Speech

/// One value per recording, used by both live preview and the final callback.
struct Transcript {
    private struct Piece {
        let text: String
        let start: Double?
        let end: Double?
        let settled: Bool
    }
    private var pieces: [Piece] = []
    private var lastUpdate: Double?
    private var lastSound: Double?
    private var resumed = false
    private var floor: Float = 0.001
    private var loud: Float = 0.01

    // Fallback evidence for engines that omit utterance metadata. Never cut audio here.
    mutating func observe(rms: Float, at now: Double) {
        floor += (rms - floor) * (rms < floor ? 0.24 : 0.005)
        loud = max(rms, loud * 0.985)
        guard rms > max(0.0004, min(floor * 3, loud * 0.22)) else { return }
        if let lastSound, now - lastSound >= 0.8, !pieces.isEmpty { resumed = true }
        lastSound = now
    }

    mutating func consume(_ result: SFSpeechRecognitionResult, at now: Double) -> String {
        let best = result.bestTranscription
        let end = best.segments.last.map { $0.timestamp + $0.duration }
        return update(best.formattedString, start: best.segments.first?.timestamp, end: end,
                      settled: result.speechRecognitionMetadata != nil, final: result.isFinal, at: now)
    }

    var text: String { pieces.map(\.text).reduce("", Self.join) }

    @discardableResult
    mutating func update(_ raw: String, start: Double? = nil, end: Double? = nil,
                         settled: Bool = false, final: Bool = false, at now: Double) -> String {
        let value = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty else { return text }
        // macOS 15 supplies placeholder 0..0.01 timings for new partial results.
        // A later metadata-bearing partial corrects that same utterance's timestamps.
        let timed = (settled || final) && (end ?? 0) > (start ?? 0)
        let next = Piece(text: value, start: timed ? start : nil, end: timed ? end : nil, settled: settled)
        defer { lastUpdate = now; resumed = false }
        guard let previous = pieces.last else { pieces.append(next); return value }
        let old = Self.key(previous.text), new = Self.key(value)
        let distinct = !new.isEmpty && !old.isEmpty && !new.hasPrefix(old) && !old.hasPrefix(new)
        let advanced = next.start.flatMap { s in previous.end.map { s >= $0 + 0.18 } } ?? false

        // A server may return cumulative results again. Replace only the covered range.
        if pieces.count > 1 && !advanced {
            for index in pieces.indices.dropLast() {
                let first = pieces[index]
                let prefix = Self.key(first.text)
                let coversText = !prefix.isEmpty && new.count > prefix.count && new.hasPrefix(prefix)
                    && (new.hasPrefix(Self.key(pieces[index...].map(\.text).joined())) || new.hasSuffix(old))
                // Never take a placeholder timestamp as proof of a whole-session rewrite.
                let coversTime = final && (next.end ?? 0) > (first.end ?? .infinity) + 0.4
                    && abs((next.start ?? -2) - (first.start ?? -4)) < 0.18
                    && (new.hasPrefix(prefix) || new.hasSuffix(old))
                if coversText || coversTime {
                    pieces.replaceSubrange(index..., with: [next])
                    return text
                }
            }
        }

        // A metadata-bearing partial followed by a fresh hypothesis is a segment boundary,
        // even when the user deliberately repeats the same word or opening syllable.
        let fresh = previous.settled && !settled && !final
        let cumulative = new.count > old.count && new.hasPrefix(old) && !resumed
        let fallback = !previous.settled && !settled && !final && distinct
            && (resumed || now - (lastUpdate ?? now) >= 1.4)
        if advanced || (fresh && !cumulative) || fallback {
            pieces.append(next)
        } else {
            pieces[pieces.count - 1] = next
        }
        return text
    }

    private static func key(_ text: String) -> String {
        String(text.lowercased().filter { !$0.isWhitespace && !$0.isPunctuation })
    }

    private static func join(_ left: String, _ right: String) -> String {
        guard let l = left.last, let r = right.first else { return left + right }
        let cjk = (l.unicodeScalars.first?.value ?? 0) >= 0x2E80 || (r.unicodeScalars.first?.value ?? 0) >= 0x2E80
        let separator = r.isPunctuation ? "" : cjk ? (l.isPunctuation ? "" : "，") : " "
        return left + separator + right
    }
}

func inputRMS(_ channel: UnsafePointer<Float>, count: Int) -> Float {
    guard count > 0 else { return 0 }
    var energy: Float = 0
    for i in 0..<count { energy += channel[i] * channel[i] }
    return sqrt(energy / Float(count))
}
