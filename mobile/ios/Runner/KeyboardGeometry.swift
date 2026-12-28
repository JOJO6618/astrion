import Flutter
import UIKit

/// Measure UIKit's docked keyboard, independently of Flutter's interpolation
/// of keyboard notifications. Third-party keyboards can change targets mid-slide.
final class KeyboardGeometry: NSObject, FlutterStreamHandler {
  private weak var controller: FlutterViewController?
  private var channel: FlutterEventChannel?
  private var observer: UIView?

  func register(_ controller: FlutterViewController?) {
    guard let controller else { return }
    self.controller = controller
    channel = FlutterEventChannel(
      name: "com.cyjai.astrion.mobile/keyboard", binaryMessenger: controller.binaryMessenger)
    channel?.setStreamHandler(self)
  }

  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    guard #available(iOS 15.0, *), let root = controller?.view else {
      events(FlutterEndOfEventStream)
      return nil
    }
    observer?.removeFromSuperview()
    let probe = KeyboardGuideProbe(frame: root.bounds)
    probe.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    probe.isUserInteractionEnabled = false
    probe.accessibilityElementsHidden = true
    probe.isOpaque = false
    root.addSubview(probe)
    observer = probe
    probe.start(events)
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    observer?.removeFromSuperview()
    observer = nil
    return nil
  }
}

@available(iOS 15.0, *)
private final class KeyboardGuideProbe: UIView {
  private let marker = UIView()
  private var displayLink: CADisplayLink?
  private var emit: FlutterEventSink?
  private var last: (shown: CGFloat, target: CGFloat)?

  func start(_ events: @escaping FlutterEventSink) {
    emit = events
    // Use our own guide, leaving the Flutter view's safe-area policy alone.
    if #available(iOS 17.0, *) { keyboardLayoutGuide.usesBottomSafeArea = false }
    marker.translatesAutoresizingMaskIntoConstraints = false
    addSubview(marker)
    NSLayoutConstraint.activate([
      marker.leadingAnchor.constraint(equalTo: leadingAnchor),
      marker.widthAnchor.constraint(equalToConstant: 1),
      marker.topAnchor.constraint(equalTo: keyboardLayoutGuide.topAnchor),
      marker.bottomAnchor.constraint(equalTo: bottomAnchor),
    ])
    layoutIfNeeded()
    publish(marker.bounds.height)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard emit != nil, window != nil, displayLink == nil else { return }
    // The composer follows presentation geometry. Attachment flights also
    // need Auto Layout's destination before the first visible movement.
    let link = CADisplayLink(target: self, selector: #selector(sample))
    link.add(to: .main, forMode: .common)
    displayLink = link
  }

  @objc private func sample() {
    let target = marker.bounds.height
    let shown = marker.layer.presentation()?.bounds.height ?? target
    if abs(shown - target) < 0.25 {
      publish(target)
      displayLink?.invalidate()
      displayLink = nil
    } else {
      publish(shown)
    }
  }

  private func inset(_ height: CGFloat) -> CGFloat {
    let value = max(0, min(bounds.height, height))
    if #unavailable(iOS 17.0), value <= safeAreaInsets.bottom + 0.5 { return 0 }
    return value
  }

  private func publish(_ height: CGFloat) {
    let shown = inset(height)
    let target = inset(marker.bounds.height)
    guard last?.shown != shown || last?.target != target else { return }
    last = (shown, target)
    emit?(["shown": Double(shown), "target": Double(target)])
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window == nil {
      displayLink?.invalidate()
      displayLink = nil
    } else {
      setNeedsLayout()
    }
  }
}
