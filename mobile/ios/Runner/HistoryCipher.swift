import CryptoKit
import Flutter
import Foundation

// The app owns file I/O. Only the key is in device-only Keychain storage.
// Authenticate the host and conversation identifier along with the payload.
enum HistoryCipher {
  static func register(_ messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "com.cyjai.astrion.mobile/history", binaryMessenger: messenger)
    let queue = DispatchQueue(label: "com.cyjai.astrion.history.cipher", qos: .userInitiated)
    channel.setMethodCallHandler { call, result in
      let seal = call.method == "seal"
      guard seal || call.method == "open" else { result(FlutterMethodNotImplemented); return }
      guard let args = call.arguments as? [String: Any],
            let key = args["key"] as? FlutterStandardTypedData, key.data.count == 32,
            let payload = args["data"] as? FlutterStandardTypedData,
            let scope = args["scope"] as? String, !scope.isEmpty else {
        result(FlutterError(code: "invalid_history", message: nil, details: nil))
        return
      }
      let secret = SymmetricKey(data: key.data)
      let input = payload.data
      let associated = Data(scope.utf8)
      queue.async {
        let output: Data?
        do {
          if seal {
            output = try AES.GCM.seal(input, using: secret, authenticating: associated).combined
          } else {
            let box = try AES.GCM.SealedBox(combined: input)
            output = try AES.GCM.open(box, using: secret, authenticating: associated)
          }
        } catch {
          output = nil
        }
        DispatchQueue.main.async {
          if let output { result(FlutterStandardTypedData(bytes: output)) }
          else { result(FlutterError(code: "history_cipher", message: nil, details: nil)) }
        }
      }
    }
  }
}
