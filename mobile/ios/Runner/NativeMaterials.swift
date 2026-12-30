import Flutter
import UIKit

final class MaterialFactory: NSObject, FlutterPlatformViewFactory {
  static let viewType = "com.cyjai.astrion.mobile/material"
  private let messenger: FlutterBinaryMessenger

  init(messenger: FlutterBinaryMessenger) {
    self.messenger = messenger
  }

  func createArgsCodec() -> FlutterMessageCodec & NSObjectProtocol {
    FlutterStandardMessageCodec.sharedInstance()
  }

  func create(withFrame frame: CGRect, viewIdentifier viewId: Int64, arguments args: Any?)
    -> FlutterPlatformView
  {
    MaterialPlatformView(
      frame: frame, id: viewId, options: args as? [String: Any] ?? [:], messenger: messenger)
  }
}

class NativeSurface: UIView {
  var send: ((String, String) -> Void)?
  func apply(_ options: [String: Any]) {}

  func surfaceTint(_ options: [String: Any]) -> UIColor? {
    guard let argb = (options["tint"] as? NSNumber)?.uint32Value else { return nil }
    return UIColor(
      red: CGFloat((argb >> 16) & 255) / 255, green: CGFloat((argb >> 8) & 255) / 255,
      blue: CGFloat(argb & 255) / 255, alpha: CGFloat(argb >> 24) / 255)
  }
}

private final class MaterialPlatformView: NSObject, FlutterPlatformView {
  private let surface: NativeSurface
  private let channel: FlutterMethodChannel

  init(frame: CGRect, id: Int64, options: [String: Any], messenger: FlutterBinaryMessenger) {
    switch options["kind"] as? String {
    case "dock":
      if #available(iOS 26.0, *) {
        surface = NativeTabDock(frame: frame)
      } else {
        surface = GlassDock(frame: frame)
      }
    case "toggle": surface = NativeSwitch(frame: frame)
    case "effort": surface = EffortControl(frame: frame)
    case "pulse": surface = StatusPulse(frame: frame)
    case "sweep": surface = CaptionLight(frame: frame)
    default: surface = MaterialSurface(frame: frame)
    }
    channel = FlutterMethodChannel(
      name: "\(MaterialFactory.viewType)/\(id)", binaryMessenger: messenger)
    super.init()
    surface.send = { [weak self] scope, id in
      self?.channel.invokeMethod("action", arguments: ["scope": scope, "id": id])
    }
    surface.apply(options)
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "update", let options = call.arguments as? [String: Any] else {
        result(FlutterMethodNotImplemented)
        return
      }
      if options["restoreBackdrop"] as? Bool == true, let surface = self?.surface {
        // Keep Flutter's backing until the mask and effect are committed together.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        CATransaction.setCompletionBlock { result(nil) }
        UIView.performWithoutAnimation {
          surface.apply(options)
          surface.layoutIfNeeded()
        }
        CATransaction.commit()
        return
      }
      self?.surface.apply(options)
      // Report the resting capsule to the Flutter copy used under a page
      // transition. Older iOS versions keep the existing compact preset.
      if #available(iOS 26.0, *), self?.surface is NativeTabDock {
        result(["width": Double(NativeTabDock.lensWidth),
                "height": Double(NativeTabDock.lensHeight)])
      } else {
        result(nil)
      }
    }
  }

  deinit {
    channel.setMethodCallHandler(nil)
  }

  func view() -> UIView { surface }
}

private final class EdgeMask: UIView {
  override class var layerClass: AnyClass { CAGradientLayer.self }

  init(frame: CGRect, top: Bool, dark: Bool) {
    super.init(frame: frame)
    let gradient = layer as! CAGradientLayer
    gradient.startPoint = CGPoint(x: 0.5, y: top ? 0 : 1)
    gradient.endPoint = CGPoint(x: 0.5, y: top ? 1 : 0)
    // Match the paper fade in Flutter's Mist during settings transitions.
    let blend = top && dark
    gradient.locations = blend ? [0, 0.35, 0.52, 0.74, 0.97, 1] : [0, 0.35, 0.56, 0.72, 0.83, 0.93, 1]
    let opacity: [CGFloat] = blend ? [1, 1, 0.86, 0.35, 0, 0] : [1, 1, 0.998, 0.97, 0.76, 0.26, 0]
    gradient.colors = opacity.map {
      UIColor.white.withAlphaComponent($0).cgColor
    }
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }
}

/// Each edge is a single UIKit hierarchy. Only the top toolbar handles events.
final class MaterialSurface: NativeSurface {
  private enum Kind: String {
    case glass, top, bottom, history
    var edge: Bool { self == .top || self == .bottom }
  }

  let effectView = UIVisualEffectView()
  private(set) var toolbar: NativeToolbar?
  private(set) var animator: UIViewPropertyAnimator?
  private var kind: Kind?
  private var radius: CGFloat = 0
  private var strength: CGFloat = 1
  private var tint: UIColor?
  private var reduced = false

  override init(frame: CGRect) {
    super.init(frame: frame)
    isUserInteractionEnabled = false
    accessibilityElementsHidden = true
    addSubview(effectView)
    for name in [
      UIAccessibility.reduceTransparencyStatusDidChangeNotification,
      UIAccessibility.darkerSystemColorsStatusDidChangeNotification,
    ] {
      NotificationCenter.default.addObserver(
        self, selector: #selector(accessibilityChanged), name: name, object: nil)
    }
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }

  deinit {
    animator?.stopAnimation(true)
    NotificationCenter.default.removeObserver(self)
  }

  override func apply(_ options: [String: Any]) {
    guard let name = options["kind"] as? String, let next = Kind(rawValue: name) else { return }
    let dark = (options["dark"] as? Bool) == true
    let style: UIUserInterfaceStyle = dark ? .dark : .light
    let color = surfaceTint(options)
    let restore = (next == .history || next == .top) && options["restoreBackdrop"] as? Bool == true
    let refresh = kind != next || tint != color || overrideUserInterfaceStyle != style
    kind = next
    tint = color
    overrideUserInterfaceStyle = style
    radius = CGFloat((options["radius"] as? NSNumber)?.doubleValue ?? 0)
    strength = min(1, max(0, CGFloat((options["strength"] as? NSNumber)?.doubleValue ?? 1)))
    if let data = options["toolbar"] as? [String: Any], next == .top {
      if toolbar == nil {
        let controls = NativeToolbar(frame: bounds)
        addSubview(controls)
        toolbar = controls
        isUserInteractionEnabled = true
        accessibilityElementsHidden = false
      }
      toolbar?.apply(data, style: style) { [weak self] in self?.send?($0, $1) }
    } else if toolbar != nil {
      toolbar?.removeFromSuperview()
      toolbar = nil
      isUserInteractionEnabled = false
      accessibilityElementsHidden = true
    }
    if refresh {
      rebuild()
    } else if restore && next == .top {
      // Rebind the backdrop without clearing the live gradient mask or briefly
      // exposing the transcript between two UIVisualEffectView layouts.
      if !reduced { bindEdgeEffect() }
      setNeedsLayout()
    } else if restore {
      rebuild()
    } else {
      updateStrength()
      setNeedsLayout()
    }
  }

  @objc private func accessibilityChanged() { rebuild() }

  private func rebuild() {
    animator?.stopAnimation(true)
    animator = nil
    effectView.effect = nil
    effectView.mask = nil
    effectView.backgroundColor = .clear
    effectView.contentView.backgroundColor = .clear
    reduced = UIAccessibility.isReduceTransparencyEnabled || UIAccessibility.isDarkerSystemColorsEnabled
    defer { updateStrength(); setNeedsLayout() }
    if reduced {
      effectView.backgroundColor = tint?.withAlphaComponent(1) ?? .systemBackground
    } else if kind == .glass {
      if #available(iOS 26.0, *) {
        // Regular glass adapts blur and luminosity to keep foreground text
        // legible while the transcript moves beneath the rounded field.
        let glass = UIGlassEffect(style: .regular)
        glass.isInteractive = true
        glass.tintColor = tint
        effectView.effect = glass
      } else {
        effectView.effect = UIBlurEffect(style: .systemMaterial)
        effectView.contentView.backgroundColor = tint
      }
    } else if kind?.edge == true {
      bindEdgeEffect()
    }
  }

  private func bindEdgeEffect() {
    effectView.effect = UIBlurEffect(style: .systemUltraThinMaterial)
    // Mask the tint with the blur. Toolbar controls are outside the effect view.
    effectView.contentView.backgroundColor = tint ?? .clear
  }

  private func updateStrength() {
    guard kind == .history else { return }
    if reduced {
      effectView.backgroundColor = UIColor.systemBackground.withAlphaComponent(strength)
      return
    }
    // Do not keep the system in an outstanding animation transaction at
    // either endpoint. Only an in-progress drag needs a scrubbable effect.
    if strength == 0 || strength == 1 {
      if let transition = animator {
        animator = nil
        transition.stopAnimation(false)
        transition.finishAnimation(at: strength == 1 ? .end : .start)
      }
      // UIKit can leave its empty transition effect installed at .start.
      // Normalize only that endpoint, keeping an existing finished blur intact.
      UIView.performWithoutAnimation {
        if strength == 0 { effectView.effect = nil }
        else if !(effectView.effect is UIBlurEffect) {
          effectView.effect = UIBlurEffect(style: .systemUltraThinMaterial)
        }
      }
      return
    }
    if animator == nil {
      effectView.effect = nil
      let effect = UIBlurEffect(style: .systemUltraThinMaterial)
      let transition = UIViewPropertyAnimator(duration: 1, curve: .linear) { [weak effectView] in
        effectView?.effect = effect
      }
      transition.scrubsLinearly = true
      transition.startAnimation()
      transition.pauseAnimation()
      animator = transition
    }
    animator?.fractionComplete = strength
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let resize = effectView.frame.size != bounds.size
    effectView.frame = bounds
    toolbar?.frame = bounds
    if kind?.edge == true {
      // UIKit copies a directly assigned mask to the private effect layers.
      // Reassign after rotation / inset changes so those copies resize too.
      if resize || effectView.mask == nil {
        effectView.mask = EdgeMask(frame: bounds, top: kind == .top,
                                   dark: overrideUserInterfaceStyle == .dark)
      }
    } else if kind == .glass {
      let r = min(radius, min(bounds.width, bounds.height) / 2)
      if #available(iOS 26.0, *), !reduced {
        effectView.cornerConfiguration = .corners(radius: .fixed(r))
      } else {
        effectView.layer.cornerCurve = .continuous
        effectView.layer.cornerRadius = r
        effectView.clipsToBounds = true
      }
    }
  }
}
