import AVFoundation
import Flutter
import UIKit

enum VideoCover {
  private static let queue = DispatchQueue(label: "com.cyjai.astrion.video-cover", qos: .userInitiated)

  static func register(_ messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "com.cyjai.astrion.mobile/video-cover", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, reply in
      guard call.method == "read", let path = call.arguments as? String else {
        reply(FlutterMethodNotImplemented)
        return
      }
      queue.async {
        let result = autoreleasepool { preview(URL(fileURLWithPath: path)) }
        DispatchQueue.main.async { reply(result) }
      }
    }
  }

  private static func preview(_ url: URL) -> [String: Any]? {
    let asset = AVURLAsset(url: url)
    let duration = asset.duration.seconds
    guard duration.isFinite, duration > 0 else { return nil }
    let generator = AVAssetImageGenerator(asset: asset)
    generator.appliesPreferredTrackTransform = true
    generator.maximumSize = CGSize(width: 512, height: 512)
    generator.requestedTimeToleranceBefore = .zero
    for time in [min(0.5, duration * 0.1), min(3, duration * 0.35), 0] {
      let point = CMTime(seconds: time, preferredTimescale: 600)
      guard let frame = try? generator.copyCGImage(at: point, actualTime: nil) else { continue }
      if time > 0, let ctx = CGContext(data: nil, width: 8, height: 8, bitsPerComponent: 8,
          bytesPerRow: 8, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0) {
        ctx.draw(frame, in: CGRect(x: 0, y: 0, width: 8, height: 8))
        if let data = ctx.data, UnsafeRawBufferPointer(start: data, count: 64).allSatisfy({ $0 < 20 }) { continue }
      }
      if let jpeg = UIImage(cgImage: frame).jpegData(compressionQuality: 0.84) {
        return ["jpeg": FlutterStandardTypedData(bytes: jpeg), "seconds": duration]
      }
    }
    return nil
  }
}
