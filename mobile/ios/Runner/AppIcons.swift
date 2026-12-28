import Flutter
import UIKit

/// UIKit owns this device-wide preference. Do not mirror it in account settings.
enum AppIcons {
  private static let primary = "asta_close_apricot"
  private static var changing = false

  static func register(_ messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "com.cyjai.astrion.mobile/app-icons", binaryMessenger: messenger)
    let icons = Bundle.main.infoDictionary?["CFBundleIcons"] as? [String: Any]
    let alternatives = icons?["CFBundleAlternateIcons"] as? [String: Any] ?? [:]
    channel.setMethodCallHandler { call, reply in
      let app = UIApplication.shared
      let current = app.alternateIconName ?? primary
      switch call.method {
      case "current":
        reply(current)
      case "apply":
        guard let name = call.arguments as? String,
              name == primary || alternatives[name] != nil else {
          reply(FlutterError(code: "unknown_icon", message: nil, details: nil))
          return
        }
        guard !changing else {
          reply(FlutterError(code: "busy", message: nil, details: nil))
          return
        }
        if current == name { reply(current); return }
        guard app.supportsAlternateIcons else {
          reply(FlutterError(code: "unsupported", message: nil, details: nil))
          return
        }
        changing = true
        app.setAlternateIconName(name == primary ? nil : name) { error in
          DispatchQueue.main.async {
            changing = false
            if let error {
              reply(FlutterError(code: "icon_change", message: error.localizedDescription, details: nil))
            } else {
              reply(UIApplication.shared.alternateIconName ?? primary)
            }
          }
        }
      default:
        reply(FlutterMethodNotImplemented)
      }
    }
  }
}
