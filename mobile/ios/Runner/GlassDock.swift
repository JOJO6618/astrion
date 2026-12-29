import UIKit

// UIButton resets its built-in image alpha on highlight and layout. Keep just
// one visual image so the unwarped template cannot show through underneath.
final class DockButton: UIButton {
  var regular: UIImage?
  var selectedGlyph: UIImage?
  let glyph = UIImageView()
  var source: UIImage? { isSelected ? selectedGlyph ?? regular : regular }
}

/// Transparent tab buttons share one selection lens. There is no full-width
/// glass surface or segmented-control background behind the buttons.
final class GlassDock: NativeSurface, UIGestureRecognizerDelegate {
  let lens = UIVisualEffectView()
  private(set) var buttons = [DockButton]()
  private let badge = UIView()
  private let feedback = UISelectionFeedbackGenerator()
  private var items = [[String: String]]()
  private var scope = ""
  private var index = 0
  private var trackingIndex: Int?
  private var originals = [ObjectIdentifier: DockMask]()
  private var clock: CADisplayLink?
  private var motionID = 0
  private var lastDraw: (CGRect, CGRect, Int)?
  private var haptic = false
  private var still = false
  private var span: CGFloat { bounds.width / CGFloat(max(1, items.count)) }
  private lazy var pan = UIPanGestureRecognizer(target: self, action: #selector(drag))

  override init(frame: CGRect) {
    super.init(frame: frame)
    backgroundColor = .clear
    if #available(iOS 26.0, *) {
      let effect = UIGlassEffect(style: .clear)
      effect.isInteractive = true
      lens.effect = effect
      lens.cornerConfiguration = .corners(radius: .fixed(20))
    } else {
      lens.effect = UIBlurEffect(style: .systemMaterial)
      lens.clipsToBounds = true
      lens.layer.cornerRadius = 20
      lens.layer.cornerCurve = .continuous
    }
    // Only the empty backdrop goes through UIKit glass. The glyphs are
    // sampled once above it so a second lens cannot blur or stretch them.
    lens.contentView.backgroundColor = .clear
    lens.contentView.layer.cornerCurve = .continuous
    lens.isUserInteractionEnabled = false
    addSubview(lens)
    pan.delegate = self
    addGestureRecognizer(pan)
    badge.backgroundColor = .systemBlue
    badge.layer.cornerRadius = 3.5
    badge.isUserInteractionEnabled = false
    addSubview(badge)
    accessibilityIdentifier = "astrion.dock"
    accessibilityTraits = .tabBar
    isAccessibilityElement = false
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }

  override func apply(_ options: [String: Any]) {
    guard let data = options["control"] as? [String: Any],
          let tabs = data["items"] as? [[String: String]], !tabs.isEmpty,
          let selected = data["index"] as? Int, tabs.indices.contains(selected) else { return }
    overrideUserInterfaceStyle = options["dark"] as? Bool == true ? .dark : .light
    scope = data["scope"] as? String ?? ""
    haptic = data["haptic"] as? Bool == true
    let reduce = data["still"] as? Bool == true || UIAccessibility.isReduceMotionEnabled
    if still != reduce {
      still = reduce
      lastDraw = nil
      setNeedsLayout()
    }
    badge.isHidden = data["waiting"] as? Bool != true
    if items != tabs {
      lastDraw = nil
      trackingIndex = nil
      buttons.forEach { $0.removeFromSuperview() }
      originals.removeAll()
      items = tabs
      buttons = tabs.enumerated().map { offset, tab in
        let button = DockButton(frame: .zero)
        button.tag = offset
        button.tintColor = .label
        button.accessibilityIdentifier = "astrion.tab." + (tab["id"] ?? "")
        button.accessibilityLabel = tab["label"]
        let name = tab["icon"] ?? ""
        button.regular = NativeGlyph.image(name, size: name == "asta" ? 22 : 18)
        if tab["id"] == "home" {
          button.selectedGlyph = NativeGlyph.image("mobile-home-fill", size: 18)
        }
        button.addTarget(self, action: #selector(tap(_:)), for: .touchUpInside)
        button.addTarget(self, action: #selector(press(_:)), for: .touchDown)
        button.addTarget(self, action: #selector(releasePress), for: [.touchCancel, .touchUpOutside])
        if tab["id"] == "agent" {
          button.addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(hold(_:))))
          button.accessibilityCustomActions = [UIAccessibilityCustomAction(
            name: data["unpin"] as? String ?? "Unpin", target: self, selector: #selector(unpin))]
        }
        button.glyph.isUserInteractionEnabled = false
        button.glyph.isAccessibilityElement = false
        button.addSubview(button.glyph)
        insertSubview(button, belowSubview: badge)
        return button
      }
      setNeedsLayout()
      select(selected, notify: false, animate: false)
    } else if selected != index {
      select(selected, notify: false)
    }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    for (i, button) in buttons.enumerated() {
      button.frame = CGRect(x: CGFloat(i) * span, y: 0, width: span, height: bounds.height)
    }
    badge.frame = CGRect(x: bounds.width - span / 2 + 10, y: bounds.midY - 15, width: 7, height: 7)
    lens.bounds.size = CGSize(width: min(62, max(0, span - 4)), height: min(40, bounds.height))
    lens.contentView.layer.cornerRadius = lens.bounds.height / 2
    if trackingIndex == nil { lens.center = centerFor(index) }
    drawGlyphs()
  }

  private func centerFor(_ i: Int) -> CGPoint {
    CGPoint(x: (CGFloat(i) + 0.5) * span, y: bounds.midY)
  }

  private func settle(_ animate: Bool = true) {
    let update = {
      self.lens.center = self.centerFor(self.index)
      self.lens.transform = .identity
    }
    guard animate, !still, window != nil else {
      stopTrackingLens()
      update()
      drawGlyphs()
      return
    }
    let generation = startTrackingLens()
    UIView.animate(withDuration: 0.34, delay: 0, usingSpringWithDamping: 0.8,
                   initialSpringVelocity: 0, options: [.allowUserInteraction, .beginFromCurrentState],
                   animations: update) { [weak self] _ in self?.finishMotion(generation) }
  }

  private func stopTrackingLens() {
    motionID &+= 1
    clock?.invalidate()
    clock = nil
  }

  private func startTrackingLens() -> Int {
    stopTrackingLens()
    let link = CADisplayLink(target: self, selector: #selector(sampleLens))
    link.add(to: .main, forMode: .common)
    clock = link
    return motionID
  }

  private func finishMotion(_ generation: Int) {
    guard generation == motionID else { return }
    stopTrackingLens()
    drawGlyphs()
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window == nil { stopTrackingLens() }
    else { setNeedsLayout() }
  }

  @objc private func sampleLens() { drawGlyphs() }

  private func drawGlyphs() {
    let area = clock == nil ? lens.frame : (lens.layer.presentation()?.frame ?? lens.frame)
    if let last = lastDraw, last == (area, bounds, index) { return }
    lastDraw = (area, bounds, index)
    for button in buttons {
      guard let original = button.source else { continue }
      var image = original
      let distance = abs(area.midX - button.center.x)
      if !still, area.height > 0, distance > 0.25,
         distance < area.width / 2 + original.size.width / 2 + 6 {
        let key = ObjectIdentifier(original)
        if originals[key] == nil { originals[key] = DockMask(original) }
        image = originals[key]?.image(center: button.center, lens: area) ?? original
      }
      button.glyph.image = image
      button.glyph.bounds.size = image.size
      button.glyph.center = CGPoint(x: button.bounds.midX, y: button.bounds.midY)
    }
  }

  private func select(_ next: Int, notify: Bool, animate: Bool = true) {
    guard items.indices.contains(next) else { return }
    let changed = index != next
    index = next
    trackingIndex = nil
    for (i, button) in buttons.enumerated() { button.isSelected = i == next }
    settle(animate)
    if notify, let id = items[next]["id"] {
      if changed && haptic { feedback.selectionChanged() }
      send?(scope, id)
    }
  }

  @objc private func tap(_ sender: UIButton) { select(sender.tag, notify: true) }
  @objc private func press(_ sender: UIButton) {
    guard sender.isSelected && !still else { return }
    let generation = startTrackingLens()
    UIView.animate(withDuration: 0.14, delay: 0, options: [.allowUserInteraction, .beginFromCurrentState]) {
      self.lens.transform = CGAffineTransform(scaleX: 1.12, y: 1.12)
    } completion: { [weak self] _ in self?.finishMotion(generation) }
  }
  @objc private func releasePress() { if trackingIndex == nil { settle() } }
  @objc private func unpin() -> Bool { send?(scope, "pin"); return true }
  @objc private func hold(_ gesture: UILongPressGestureRecognizer) {
    if gesture.state == .began { _ = unpin() }
  }
  override func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
    guard gestureRecognizer === pan else { return super.gestureRecognizerShouldBegin(gestureRecognizer) }
    let velocity = pan.velocity(in: self)
    return span > 0 && abs(velocity.x) > abs(velocity.y)
  }

  @objc private func drag() {
    guard span > 0, !items.isEmpty else { return }
    let x = min(max(pan.location(in: self).x, span / 2), bounds.width - span / 2)
    let next = min(items.count - 1, Int(x / span))
    switch pan.state {
    case .began, .changed:
      if pan.state == .began {
        stopTrackingLens()
        lens.layer.removeAllAnimations()
      }
      trackingIndex = next
      lens.center = still ? centerFor(next) : CGPoint(x: x, y: bounds.midY)
      if !still {
        let stretch = min(0.12, abs(pan.velocity(in: self).x) / 9500)
        lens.transform = CGAffineTransform(scaleX: 1.13 + stretch, y: 1.12 - stretch * 0.4)
      }
      drawGlyphs()
    case .ended:
      if trackingIndex != nil { select(next, notify: true) }
    case .cancelled, .failed:
      trackingIndex = nil
      settle()
    default: break
    }
  }
}

/// Sample just the small template glyph, never the screen or a full dock bitmap.
/// Transparent padding leaves room for displacement as the lens crosses an edge.
struct DockMask {
  private let samples: [UInt8]
  private let side: Int
  private let scale: CGFloat
  private static let space = CGColorSpaceCreateDeviceRGB()
  private static let flags = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue

  init?(_ source: UIImage) {
    guard let image = source.cgImage else { return nil }
    scale = source.scale
    side = max(image.width, image.height) + Int(14 * source.scale)
    guard let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8,
                              bytesPerRow: side * 4, space: Self.space, bitmapInfo: Self.flags),
          let buffer = ctx.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
    ctx.draw(image, in: CGRect(x: (side - image.width) / 2, y: (side - image.height) / 2,
                               width: image.width, height: image.height))
    samples = (0..<(side * side)).map { buffer[$0 * 4 + 3] }
  }

  // Inverse mapping. At the capsule edge the displacement and its derivative
  // both reach zero, so no seam travels across the stationary part of the icon.
  static func magnification(x: CGFloat, y: CGFloat, radius: CGFloat, straight: CGFloat) -> CGFloat {
    let dx = max(0, abs(x) - straight)
    let r2 = (dx * dx + y * y) / (radius * radius)
    guard r2 < 1 else { return 0 }
    let r = sqrt(r2)
    let t = min(1, (1 - r) / 0.52)
    return (0.115 + 0.14 * r) * t * t * (3 - 2 * t)
  }

  func image(center: CGPoint, lens: CGRect) -> UIImage? {
    guard lens.height > 0,
          let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8,
                              bytesPerRow: side * 4, space: Self.space, bitmapInfo: Self.flags),
          let pixels = ctx.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
    let half = CGFloat(side - 1) * 0.5
    let radius = lens.height * scale / 2
    let straight = max(0, lens.width * scale / 2 - radius)
    let originX = (center.x - lens.midX) * scale - half
    let originY = (center.y - lens.midY) * scale - half
    // Fade the distortion into the untouched source as the lens settles.
    let progress = min(1, abs(center.x - lens.midX) / 14)
    let strength = progress * progress * (3 - 2 * progress)
    for row in 0..<side {
      let y = originY + CGFloat(row)
      for col in 0..<side {
        let x = originX + CGFloat(col)
        let k = strength * Self.magnification(x: x, y: y, radius: radius, straight: straight)
        let sx = CGFloat(col) - x * k
        let sy = CGFloat(row) - y * k * 1.25
        guard sx >= 0, sy >= 0, sx < CGFloat(side - 1), sy < CGFloat(side - 1) else { continue }
        let i = Int(sx), j = Int(sy), p = j * side + i
        let fx = sx - CGFloat(i), fy = sy - CGFloat(j)
        let upper = CGFloat(samples[p]) * (1 - fx) + CGFloat(samples[p + 1]) * fx
        let lower = CGFloat(samples[p + side]) * (1 - fx) + CGFloat(samples[p + side + 1]) * fx
        let alpha = upper * (1 - fy) + lower * fy
        pixels[(row * side + col) * 4 + 3] = UInt8(clamping: Int(alpha.rounded()))
      }
    }
    guard let image = ctx.makeImage() else { return nil }
    return UIImage(cgImage: image, scale: scale, orientation: .up).withRenderingMode(.alwaysTemplate)
  }
}

/// iOS 26 uses the system's two image layers. Only completed selections cross
/// the Flutter channel. A tab crossed by the lens doesn't navigate the app.
@available(iOS 26.0, *)
final class NativeTabDock: NativeSurface, UITabBarDelegate, UIGestureRecognizerDelegate {
  private let slot = UIView()
  private let bar = LensBar()
  private let badge = UIView()
  private let feedback = UISelectionFeedbackGenerator()
  private var tabs = [[String: String]]()
  private var scope = ""
  private var index = 0
  private var haptic = false
  private var still = false
  private var holdingAgent = false
  private lazy var hold = UILongPressGestureRecognizer(target: self, action: #selector(handleHold(_:)))

  // Flutter owns the visible cell width. Its platform view also includes
  // room for the pressed lens, which is not part of the hit grid.
  private var cellWidth: CGFloat = 0
  private var pitch: CGFloat {
    let available = bounds.width / CGFloat(max(1, tabs.count))
    return cellWidth > 0 ? min(cellWidth, available) : available
  }
  private var barWidth: CGFloat {
    let outerInset: CGFloat = 21
    guard tabs.count == 4 else {
      return pitch * CGFloat(tabs.count) + 2 * (outerInset + 8)
    }
    // The compact four-item bar spaces the centers between two fixed end
    // buttons. Include one native button and the two 4 pt platter insets.
    // The visible lens remains independent of this pre-layout button width.
    let buttonWidth: CGFloat = pitch <= 74 ? 74 : 94
    return 3 * pitch + buttonWidth + 2 * (outerInset + 4)
  }
  private static let barHeight: CGFloat = 62
  static let lensWidth: CGFloat = 66
  static let lensHeight: CGFloat = 41

  override init(frame: CGRect) {
    super.init(frame: frame)
    backgroundColor = .clear
    addSubview(slot)
    slot.addSubview(bar)
    bar.selectionSize = CGSize(width: Self.lensWidth, height: Self.lensHeight)
    bar.traitOverrides.horizontalSizeClass = .compact
    bar.tintColor = .label
    bar.unselectedItemTintColor = .label
    bar.delegate = self
    bar.accessibilityIdentifier = "astrion.dock"
    hold.delegate = self
    bar.addGestureRecognizer(hold)
    badge.backgroundColor = .systemBlue
    badge.layer.cornerRadius = 3.5
    badge.isUserInteractionEnabled = false
    badge.isHidden = true
    addSubview(badge)
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }

  override func apply(_ options: [String: Any]) {
    guard let data = options["control"] as? [String: Any],
          let incoming = data["items"] as? [[String: String]],
          let next = data["index"] as? Int, incoming.indices.contains(next) else { return }
    overrideUserInterfaceStyle = options["dark"] as? Bool == true ? .dark : .light
    scope = data["scope"] as? String ?? ""
    haptic = data["haptic"] as? Bool == true
    still = data["still"] as? Bool == true || UIAccessibility.isReduceMotionEnabled
    badge.isHidden = data["waiting"] as? Bool != true
    let width = CGFloat((data["cellWidth"] as? NSNumber)?.doubleValue ?? 0)
    if cellWidth != width {
      cellWidth = width
      setNeedsLayout()
    }
    let changed = tabs != incoming
    if changed {
      tabs = incoming
      holdingAgent = false
      hold.isEnabled = tabs.contains { $0["id"] == "agent" }
      sizeBar()
      let items = LensSymbols.items(names: tabs.map { $0["icon"] ?? "" })
      for (i, item) in items.enumerated() {
        let id = tabs[i]["id"] ?? ""
        item.accessibilityIdentifier = "astrion.tab." + id
        item.accessibilityLabel = tabs[i]["label"]
        if id == "agent" {
          item.accessibilityCustomActions = [UIAccessibilityCustomAction(
            name: data["unpin"] as? String ?? "Unpin", target: self, selector: #selector(unpin))]
        }
      }
      bar.setItems(items, animated: false)
      if !bar.bounds.isEmpty { bar.layoutIfNeeded() }
      setNeedsLayout()
    }
    guard changed || next != index else { return }
    index = next
    guard let item = bar.items?[next], bar.selectedItem !== item else { return }
    if changed || still { UIView.performWithoutAnimation { bar.selectedItem = item } }
    else { bar.selectedItem = item }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    sizeBar()
  }

  private func sizeBar() {
    guard !tabs.isEmpty, !bounds.isEmpty else { return }
    let size = CGSize(width: barWidth, height: Self.barHeight)
    if slot.bounds.size != size { slot.bounds.size = size }
    slot.center = CGPoint(x: bounds.midX, y: bounds.midY)
    // The floating platter occupies the top of the bar. Include UIKit's
    // bottom clearance even when Flutter supplies the frame after mounting.
    let height = max(size.height, bar.sizeThatFits(size).height)
    let frame = CGRect(x: 0, y: 0, width: size.width, height: height)
    if bar.frame != frame { bar.frame = frame }
    let last = bounds.midX + CGFloat(tabs.count - 1) * pitch / 2
    badge.frame = CGRect(x: last + 10, y: bounds.midY - 15, width: 7, height: 7)
  }

  func tabBar(_ tabBar: UITabBar, didSelect item: UITabBarItem) {
    let next = item.tag
    guard tabs.indices.contains(next), tabBar.items?[next] === item,
          let id = tabs[next]["id"] else { return }
    if holdingAgent {
      let previous = index
      DispatchQueue.main.async { [weak self] in
        guard let self, self.index == previous, self.tabs.indices.contains(previous) else { return }
        self.bar.selectedItem = self.bar.items?[previous]
      }
      return
    }
    if next != index && haptic { feedback.selectionChanged() }
    index = next
    send?(scope, id)
  }

  func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    guard gestureRecognizer === hold else { return true }
    guard let i = tabs.firstIndex(where: { $0["id"] == "agent" }) else { return false }
    let left = bounds.midX + (CGFloat(i) - CGFloat(tabs.count) / 2) * pitch
    let x = touch.location(in: self).x
    return x >= left && x < left + pitch
  }

  @objc private func handleHold(_ gesture: UILongPressGestureRecognizer) {
    switch gesture.state {
    case .began:
      holdingAgent = true
      _ = unpin()
    case .ended, .failed, .cancelled:
      DispatchQueue.main.async { [weak self] in self?.holdingAgent = false }
    default: break
    }
  }

  @objc private func unpin() -> Bool {
    guard tabs.contains(where: { $0["id"] == "agent" }) else { return false }
    send?(scope, "pin")
    return true
  }
}
