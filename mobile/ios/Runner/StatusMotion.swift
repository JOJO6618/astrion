import Flutter
import UIKit

/// Only the animated decoration lives here. Flutter owns the geometry, text,
/// hit targets and semantics. No display link or cross-channel frame updates.
class StatusMotion: NativeSurface {
  private var foreground = UIApplication.shared.applicationState == .active
  var canAnimate: Bool {
    window != nil && !bounds.isEmpty && foreground && !UIAccessibility.isReduceMotionEnabled
  }

  override init(frame: CGRect) {
    super.init(frame: frame)
    isUserInteractionEnabled = false
    accessibilityElementsHidden = true
    isOpaque = false
    backgroundColor = .clear
    for name in [UIApplication.willResignActiveNotification,
                 UIApplication.didBecomeActiveNotification,
                 UIAccessibility.reduceMotionStatusDidChangeNotification] {
      NotificationCenter.default.addObserver(self, selector: #selector(changed(_:)),
                                             name: name, object: nil)
    }
  }

  required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

  @objc private func changed(_ note: Notification) {
    if note.name == UIApplication.willResignActiveNotification { foreground = false }
    if note.name == UIApplication.didBecomeActiveNotification { foreground = true }
    reconcile()
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    reconcile()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    reconcile()
  }

  func reconcile() {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    updateLayers()
    CATransaction.commit()
  }

  func updateLayers() {}
}

final class StatusPulse: StatusMotion {
  private let outer = CALayer()
  private let centerDot = CALayer()
  private var card = false
  private var color = UIColor.clear

  override func apply(_ options: [String: Any]) {
    let next = (options["effect"] as? [String: Any])?["card"] as? Bool == true
    if card != next { centerDot.removeAnimation(forKey: "pulse") }
    card = next
    color = surfaceTint(options) ?? .clear
    reconcile()
  }

  override func updateLayers() {
    if centerDot.superlayer == nil {
      layer.addSublayer(outer)
      layer.addSublayer(centerDot)
    }
    outer.isHidden = !card
    if card {
      configure(outer, diameter: 24, minimum: 17, low: 0.12, high: 0.24)
      configure(centerDot, diameter: 10, minimum: 8, low: 0.66, high: 1)
    } else {
      outer.removeAnimation(forKey: "pulse")
      configure(centerDot, diameter: 8, minimum: 7, low: 0.38, high: 1)
    }
  }

  private func configure(_ dot: CALayer, diameter: CGFloat, minimum: CGFloat,
                         low: Float, high: Float) {
    dot.bounds = CGRect(x: 0, y: 0, width: diameter, height: diameter)
    dot.position = CGPoint(x: bounds.midX, y: bounds.midY)
    dot.cornerRadius = diameter / 2
    dot.backgroundColor = color.cgColor
    dot.opacity = high
    guard canAnimate else { dot.removeAnimation(forKey: "pulse"); return }
    guard dot.animation(forKey: "pulse") == nil else { return }
    let scale = CABasicAnimation(keyPath: "transform.scale")
    scale.fromValue = minimum / diameter
    scale.toValue = 1
    let alpha = CABasicAnimation(keyPath: "opacity")
    alpha.fromValue = low
    alpha.toValue = high
    let group = CAAnimationGroup()
    group.duration = 0.9
    scale.duration = group.duration
    alpha.duration = group.duration
    group.animations = [scale, alpha]
    group.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
    group.autoreverses = true
    group.repeatCount = .infinity
    dot.add(group, forKey: "pulse")
  }
}

/// The unmodified, accessible label stays in Flutter. Its glyph alpha clips
/// a single moving strip, so UIKit never needs to lay out or truncate text.
final class CaptionLight: StatusMotion {
  private let strip = CAGradientLayer()
  private let glyphs = CALayer()
  private var imageData: Data?
  private var period: TimeInterval = 0
  private var color = UIColor.clear

  override func apply(_ options: [String: Any]) {
    let effect = options["effect"] as? [String: Any]
    let data = (effect?["mask"] as? FlutterStandardTypedData)?.data
    let duration = ((effect?["durationMs"] as? NSNumber)?.doubleValue ?? 0) / 1000
    if imageData != data {
      imageData = data
      glyphs.contents = data.flatMap { UIImage(data: $0)?.cgImage }
    }
    if duration != period { strip.removeAnimation(forKey: "sweep") }
    period = duration
    color = surfaceTint(options) ?? .clear
    reconcile()
  }

  override func updateLayers() {
    if strip.superlayer == nil {
      layer.mask = glyphs
      layer.addSublayer(strip)
      strip.startPoint = CGPoint(x: 0, y: 0.5)
      strip.endPoint = CGPoint(x: 1, y: 0.5)
    }
    if glyphs.bounds.size != bounds.size { strip.removeAnimation(forKey: "sweep") }
    glyphs.frame = bounds
    let clear = color.withAlphaComponent(0).cgColor
    strip.colors = [clear, color.cgColor, clear]
    strip.bounds = CGRect(x: 0, y: 0, width: 96, height: bounds.height)
    strip.position = CGPoint(x: -59, y: bounds.midY)
    strip.isHidden = !canAnimate || glyphs.contents == nil || period <= 0
    guard !strip.isHidden else { strip.removeAnimation(forKey: "sweep"); return }
    guard strip.animation(forKey: "sweep") == nil else { return }
    let travel = CABasicAnimation(keyPath: "position.x")
    travel.fromValue = -59
    travel.toValue = bounds.width + 59
    travel.duration = period
    travel.timingFunction = CAMediaTimingFunction(name: .linear)
    travel.repeatCount = .infinity
    strip.add(travel, forKey: "sweep")
  }
}
