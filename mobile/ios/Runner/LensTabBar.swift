import UIKit

/// UIKit composites normal and selected templates on opposite sides of its lens.
@available(iOS 26.0, *)
final class LensBar: UITabBar {
  var selectionSize: CGSize?
  private var observer: UIUpdateLink?
  #if DOCK_PROBE
  private(set) var suppressed = 0
  private(set) var inspections = 0
  #endif

  override func didMoveToWindow() {
    super.didMoveToWindow()
    observer?.isEnabled = false
    observer = nil
    guard let scene = window?.windowScene else { return }
    // The scene link is passive by default. Never request continuous rendering.
    let link = UIUpdateLink(windowScene: scene)
    link.addAction(to: .beforeCATransactionCommit) { [weak self] _, _ in
      self?.updatePlatter(layout: false)
    }
    link.isEnabled = true
    observer = link
  }

  override func layoutSubviews() {
    // UIKit lays the bar out again after the selection spring finishes. It
    // schedules the return to the system cell size *inside* super. Restoring
    // bounds afterwards alone still lets that animation play and snap back.
    if let size = selectionSize, let platter = currentPlatter(),
       isResting(in: platter, size: size) {
      UIView.performWithoutAnimation { self.layoutBar() }
    } else {
      layoutBar()
    }
  }

  private func layoutBar() {
    super.layoutSubviews()
    updatePlatter(layout: true)
  }

  @MainActor
  private struct Platter {
    let host: UIView
    let rows: [CALayer]
    let branches: [CALayer]

    var isTracking: Bool {
      rows.contains { row in
        row.sublayers?.contains { ($0.delegate as? UIControl)?.isTracking == true } == true
      }
    }

    func lens(matching size: CGSize) -> UIView? {
      // With four items UIKit rounds the different button edges separately.
      let pixel = 1 / max(1, host.traitCollection.displayScale)
      let candidates = (host.layer.sublayers ?? []).compactMap { layer -> UIView? in
        guard let view = layer.delegate as? UIView, view.superview === host,
              view.layer === layer, !(view is UIControl), layer.sublayers?.isEmpty == false,
              abs(layer.bounds.width - size.width) <= pixel,
              abs(layer.bounds.height - size.height) <= pixel else { return nil }
        return view
      }
      return candidates.count == 1 ? candidates.first : nil
    }
  }

  private func isResting(in platter: Platter, size: CGSize) -> Bool {
    guard let selectedItem, let index = items?.firstIndex(where: { $0 === selectedItem }),
          let buttons = platter.rows.first?.sublayers, buttons.indices.contains(index),
          let lens = platter.lens(matching: size),
          let visible = lens.layer.presentation() else { return false }
    let target = buttons[index]
    guard target.bounds.size == size, !platter.isTracking else { return false }
    // The model layer reaches its destination before the visible spring.
    // Allow sub-point rounding at the end of the spring, never a moving lens.
    let center = target.convert(CGPoint(x: target.bounds.midX, y: target.bounds.midY),
                                to: platter.host.layer)
    return abs(lens.center.x - center.x) < 1 && abs(lens.center.y - center.y) < 1 &&
      abs(visible.position.x - center.x) < 1 && abs(visible.position.y - center.y) < 1 &&
      abs(visible.frame.width - size.width) < 1 && abs(visible.frame.height - size.height) < 1
  }

  // iOS 26.2 has a composite layer that owns a content branch, a backdrop
  // and (only during interaction) a highlight. This arrangement is undocumented.
  // Match by ownership and bounds, never by a private name or sublayer index.
  // If the structure changes, leave the system bar alone.
  private func currentPlatter() -> Platter? {
    guard let count = items?.count, count >= 2,
          let wrappers = layer.sublayers else { return nil }
    for wrapper in wrappers {
      guard let host = wrapper.delegate as? UIView,
            host.superview === self, host.layer !== wrapper,
            host.layer.superlayer === wrapper,
            wrapper.bounds.width > bounds.width * 0.5,
            let branches = wrapper.sublayers, (2...3).contains(branches.count),
            branches.contains(where: { $0 === host.layer }),
            let content = host.layer.sublayers else { continue }
      let rows = content.filter { $0.bounds.size == host.bounds.size && $0.sublayers?.count == count }
      guard rows.count == 2 else { continue }
      return Platter(host: host, rows: rows, branches: branches)
    }
    return nil
  }

  private func updatePlatter(layout: Bool) {
    #if DOCK_PROBE
    inspections += 1
    #endif
    guard let platter = currentPlatter() else { return }
    if layout, let size = selectionSize {
      sizeSelectionTargets(in: platter, size: size)
    }
    let host = platter.host
    for branch in platter.branches where branch !== host.layer && !branch.isHidden {
      guard branch.bounds == host.bounds, branch.frame == host.bounds,
            branch.delegate is UIView, branch.delegate !== host else { continue }
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      branch.isHidden = true
      CATransaction.commit()
      #if DOCK_PROBE
      suppressed += 1
      #endif
    }
  }

  // UIKit derives the lens and the cutout in the unselected icons from the
  // tab targets. Give both rows the same unscaled geometry about their original
  // centers. The moving lens and its masking layers stay under UIKit control.
  private func sizeSelectionTargets(in platter: Platter, size: CGSize) {
    let targets = platter.rows.flatMap { $0.sublayers ?? [] }
    guard let original = targets.first?.bounds.size, original.width > 0,
          targets.allSatisfy({ $0.delegate is UIView && $0.bounds.width > 0 }) else { return }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    for target in targets where target.bounds.size != size {
      target.bounds.size = size
    }
    // Only correct a lens reset to the system cell size. A pressed or
    // tracking lens has its own expanded bounds.
    guard original != size, selectedItem != nil, !platter.isTracking,
          let lens = platter.lens(matching: original) else { return }
    lens.bounds.size = size
  }
}

@MainActor
enum LensSymbols {
  static func items(names: [String], scale: CGFloat = 1) -> [UITabBarItem] {
    names.enumerated().map { index, name in
      let box: CGFloat = name == "asta" ? 22 : 18
      let shape = NativeGlyph.image(name, size: box / scale)
      let solid = shape.map { filled(name, source: $0) }
      let item = UITabBarItem(title: nil, image: shape, selectedImage: solid)
      item.tag = index
      return item
    }
  }

  private static func filled(_ name: String, source: UIImage) -> UIImage {
    let size = source.size.width
    if name == "mobile-home" { return NativeGlyph.image("mobile-home-fill", size: size) ?? source }
    guard name == "asta" || name == "layout-grid" else { return source }
    // Preserve the exact outside of the application's SVG. Fill just its interior.
    return UIGraphicsImageRenderer(size: source.size).image { context in
      source.draw(at: .zero)
      let ctx = context.cgContext
      ctx.setFillColor(UIColor.black.cgColor)
      if name == "layout-grid" {
        ctx.scaleBy(x: size / 24, y: size / 24)
        for y in [3, 14] {
          for x in [3, 14] {
            UIBezierPath(roundedRect: CGRect(x: x, y: y, width: 7, height: 7), cornerRadius: 1).fill()
          }
        }
      } else {
        ctx.scaleBy(x: size / 188, y: size / 188)
        ctx.translateBy(x: -6, y: -2)
        let inside = UIBezierPath()
        for index in 0..<6 {
          let a = CGFloat(index) * .pi / 3
          let p = CGPoint(x: 100 + 79 * cos(a), y: 100 + 79 * sin(a))
          if index == 0 { inside.move(to: p) } else { inside.addLine(to: p) }
        }
        inside.close()
        inside.fill()
        ctx.setBlendMode(.clear)
        for x in [84, 116] {
          UIBezierPath(roundedRect: CGRect(x: x - 7, y: 78, width: 14, height: 36), cornerRadius: 7).fill()
        }
      }
    }.withRenderingMode(.alwaysTemplate)
  }
}
