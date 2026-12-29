import UIKit

/// Native thumbnails follow the composer's live projected endpoints. No Flutter
/// subtree is placed in the modal and no photo data is sent on animation ticks.
final class AttachmentLanding: NSObject {
  private weak var host: AttachmentWindow?
  private var link: CADisplayLink?
  private var started: CFTimeInterval?
  private var last: CFTimeInterval?
  private var elapsed: CFTimeInterval = 0
  private var ending = false
  private var verticalStart: CGFloat?
  private final class Tile {
    let index: Int
    let start: CGRect
    let image: UIImageView
    let radius: CGFloat
    var previousY: CGFloat
    var progress: CGFloat = 0
    init(_ index: Int, _ origin: AttachmentOrigin, _ host: AttachmentWindow) {
      self.index = index
      let panel = host.container.frame
      let source = origin.rect ?? .zero
      let visible = !source.isEmpty && source.intersects(panel)
      start = visible ? source : CGRect(x: panel.midX - 35.5, y: panel.minY - 35.5, width: 71, height: 71)
      previousY = start.midY
      radius = origin.camera ? 40 : 2.2
      image = UIImageView(image: origin.image)
      image.contentMode = .scaleAspectFill
      image.clipsToBounds = true
      image.layer.cornerCurve = .continuous
      image.layer.cornerRadius = radius
      image.frame = start
      image.backgroundColor = host.theme.wash
      image.alpha = visible ? 1 : 0
      if !visible { image.image = nil }
    }
  }
  private var tiles = [Tile]()
  private let crop = UIView()

  init(host: AttachmentWindow, origins: [AttachmentOrigin]) {
    self.host = host
    super.init()
    crop.frame = host.view.bounds
    crop.isUserInteractionEnabled = false
    crop.clipsToBounds = true
    host.view.addSubview(crop)
    for (index, source) in origins.enumerated() {
      let tile = Tile(index, source, host)
      tiles.append(tile)
      crop.addSubview(tile.image)
    }
    if origins.first?.camera == true { host.container.alpha = 0 }
  }

  func start() {
    let link = CADisplayLink(target: self, selector: #selector(tick(_:)))
    self.link = link
    link.add(to: .main, forMode: .common)
  }
  func stop() {
    link?.invalidate()
    link = nil
    crop.removeFromSuperview()
  }
  private func ease(_ value: CGFloat) -> CGFloat {
    let t = max(0, min(1, value))
    return t * t * (3 - 2 * t)
  }
  @objc private func tick(_ sender: CADisplayLink) {
    guard let host, !host.closing else { stop(); return }
    let now = sender.timestamp
    let zero = started ?? now
    started = zero
    let dt = min(1.0 / 30, max(0, now - (last ?? now)))
    last = now
    if host.destinations.isEmpty, now - zero < 0.25 { return }
    elapsed = min(0.410, max(elapsed + dt, now - zero - 0.25))
    let progress = CGFloat(elapsed / 0.410)
    let horizontal = ease((progress - 0.17) / 0.78)
    let shrink = 1 - pow(1 - min(1, progress / 0.95), 3)
    let hasKeyboard = host.destinations.first?["keyboard"] as? Bool == true
    if verticalStart == nil && (hasKeyboard || progress >= 0.39) {
      verticalStart = max(0.17, min(0.39, progress))
    }
    let vertical = verticalStart.map { ease((progress - $0) / (0.95 - $0)) } ?? 0
    let reveal = ease((progress - 0.90) / 0.10)
    let screen = host.view.bounds
    let first = host.container.frame
    let mask = CAShapeLayer()
    let p = min(1, progress * 6)
    let region = CGRect(x: first.minX * (1 - p), y: first.minY * (1 - p),
                        width: first.width + (screen.width - first.width) * p,
                        height: first.height + (screen.height - first.height) * p)
    CATransaction.begin(); CATransaction.setDisableActions(true)
    mask.path = UIBezierPath(roundedRect: region, cornerRadius: 40 * (1 - p)).cgPath
    crop.layer.mask = p < 1 ? mask : nil
    for tile in tiles {
      // Only flying items depend on the composer's live target geometry.
      guard host.destinations.indices.contains(tile.index) else { continue }
      let target = host.destinations[tile.index]
      guard let rect = CGRect(attachment: target["rect"]) else {
        tile.image.alpha = 1 - ease(progress / 0.8)
        continue
      }
      let lift = CGFloat((target["lift"] as? NSNumber)?.doubleValue ?? 0) * (1 - reveal)
      let goal = rect.midY - lift
      let fraction = max(0, (vertical - tile.progress) / max(0.0001, 1 - tile.progress))
      let y = tile.previousY + (goal - tile.previousY) * fraction
      let bottom = CGFloat((target["bottom"] as? NSNumber)?.doubleValue ?? Double(screen.height)) - 4
      let width = tile.start.width + (rect.width - tile.start.width) * shrink
      let height = tile.start.height + (rect.height - tile.start.height) * shrink
      let centerY = min(y, max(goal, bottom - height / 2))
      let centerX = tile.start.midX + (rect.midX - tile.start.midX) * horizontal
      tile.previousY = centerY
      tile.progress = vertical
      tile.image.frame = progress >= 0.95 ? rect.offsetBy(dx: 0, dy: -lift) : CGRect(x: centerX - width / 2, y: centerY - height / 2, width: width, height: height)
      tile.image.layer.cornerRadius = tile.radius + (14 - tile.radius) * shrink
      if tile.image.image == nil { tile.image.alpha = min(1, progress * 4) }
      if let strip = CGRect(attachment: target["strip"]), !rect.intersects(strip) { tile.image.alpha = 1 - ease(progress / 0.75) }
    }
    CATransaction.commit()
    if progress >= 1, !ending {
      ending = true
      link?.invalidate(); link = nil
      host.events.invokeMethod("landed", arguments: nil) { [weak host] _ in host?.close(immediate: true) }
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.55) { [weak host] in host?.close(immediate: true) }
    }
  }
}
