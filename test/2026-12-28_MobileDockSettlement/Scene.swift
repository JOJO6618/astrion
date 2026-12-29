import UIKit

/// Only the real dock and image templates are mounted. No Flutter engine or account.
@main
final class SettlementScene: UIResponder, UIApplicationDelegate {
  var window: UIWindow?
  private var probes = [DockProbe]()
  private var lines = "row,selection,ms,index,step,offsetX,offsetY,modelW,modelH,width,height,glassW,glassH,maskW,maskH\n"
  private var lastSave = 0.0
  private let output: FileHandle = {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("settlement.csv")
    FileManager.default.createFile(atPath: file.path, contents: nil)
    return try! FileHandle(forWritingTo: file)
  }()

  func application(_ application: UIApplication,
                   didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
    let win = UIWindow(frame: UIScreen.main.bounds)
    let root = UIViewController()
    win.rootViewController = root
    root.view.backgroundColor = .systemBackground
    window = win
    win.makeKeyAndVisible()
    // Both mounting orders occur. The stock bar can be 62 or 83 points tall.
    probes = [DockProbe(in: root.view, row: 0, count: 3, pitch: 81, mountedFirst: true),
              DockProbe(in: root.view, row: 1, count: 4, pitch: 77, mountedFirst: false),
              DockProbe(in: root.view, row: 2, count: 4, pitch: 81, mountedFirst: true),
              DockProbe(in: root.view, row: 3, count: 4, pitch: 64, mountedFirst: false)]
    let clock = CADisplayLink(target: self, selector: #selector(tick))
    clock.add(to: .main, forMode: .common)
    return true
  }

  @objc private func tick() {
    let now = CACurrentMediaTime()
    for probe in probes {
      if let sample = probe.sample(at: now) { lines.append(sample) }
    }
    if now - lastSave > 0.3 {
      try! output.write(contentsOf: Data(lines.utf8))
      lines.removeAll(keepingCapacity: true)
      lastSave = now
    }
  }
}

@MainActor
private final class DockProbe {
  private let row: Int
  private let dock: NativeTabDock
  private let bar: LensBar
  private let pitch: CGFloat
  private var selectedAt = CACurrentMediaTime()
  private var selection = 0

  init(in root: UIView, row: Int, count: Int, pitch: Int, mountedFirst: Bool) {
    self.row = row
    self.pitch = CGFloat(pitch)
    let area = CGRect(x: 0, y: 0, width: CGFloat(pitch * count), height: 54)
    let dock = NativeTabDock(frame: mountedFirst ? .zero : area)
    self.dock = dock
    bar = dock.subviews.flatMap { $0.subviews }.compactMap { $0 as? LensBar }.first!
    var names = ["mobile-home", "asta", "layout-grid"]
    if count == 4 { names.insert("terminal", at: 2) }
    let ids = count == 4 ? ["home", "asta", "agent", "more"] : ["home", "asta", "more"]
    let items = zip(ids, names).map { ["id": $0, "icon": $1, "label": $0] }
    dock.send = { [weak self] _, id in
      guard let self, id != "pin" else { return }
      self.selection += 1
      self.selectedAt = CACurrentMediaTime()
    }
    dock.apply(["dark": row % 2 == 1, "control": ["items": items, "cellWidth": pitch,
                "scope": "test", "index": 0, "still": false] as [String: Any]])
    root.addSubview(dock)
    dock.bounds = area
    dock.center = CGPoint(x: root.bounds.midX, y: CGFloat(140 + 195 * row))
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.06) {
      dock.bounds.size = CGSize(width: area.width + 32, height: 78)
    }
  }

  func sample(at now: CFTimeInterval) -> String? {
    guard let host = bar.subviews.first(where: { $0.subviews.count >= 3 }),
          let count = bar.items?.count, let index = bar.selectedItem?.tag else { return nil }
    let rows = host.subviews.filter { $0.bounds.size == host.bounds.size && $0.subviews.count == count }
    let parts = host.subviews.filter { $0.bounds.width < 140 && $0.bounds.height > 20 }
    guard rows.count == 2, let lens = parts.first(where: { !$0.subviews.isEmpty }),
          let view = lens.layer.presentation(), let glass = view.sublayers?.first,
          let mask = parts.first(where: { $0.subviews.isEmpty })?.layer.presentation() else { return nil }
    let buttons = rows[1].subviews
    let step = buttons[1].center.x - buttons[0].center.x
    let center = host.convert(view.position, to: dock)
    let expectedX = dock.bounds.midX + (CGFloat(index) - CGFloat(count - 1) / 2) * pitch
    let sizes = [lens.bounds.size, view.frame.size, glass.bounds.size, mask.bounds.size]
    let coordinates = [step, center.x - expectedX, center.y - dock.bounds.midY]
    let values = coordinates + sizes.flatMap { [$0.width, $0.height] }
    let timing = Int(((now - selectedAt) * 1000).rounded())
    return "\(row),\(selection),\(timing),\(index)," +
      values.map { String(format: "%.3f", Double($0)) }.joined(separator: ",") + "\n"
  }
}
