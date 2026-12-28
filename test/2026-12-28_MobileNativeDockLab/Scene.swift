import UIKit

/// Test-only application. The single context uses synthetic backgrounds and no account data.
@main
final class Scene: UIResponder, UIApplicationDelegate, UITabBarDelegate {
  var window: UIWindow?
  private var markers = [UIView]()
  private var bars = [UITabBar]()
  private var changes = [String]()

  func application(_ application: UIApplication,
                   didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
    let win = UIWindow(frame: UIScreen.main.bounds)
    let root = UIViewController()
    win.rootViewController = root
    window = win
    root.view.backgroundColor = UIColor(white: 0.975, alpha: 1)
    win.makeKeyAndVisible()
    for row in 0..<6 { addRow(row, in: root.view) }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { self.record() }
    return true
  }

  private func addRow(_ row: Int, in host: UIView) {
    let y = CGFloat(125 + row * 121)
    let surface = UIView(frame: CGRect(x: 0, y: y - 60, width: host.bounds.width, height: 121))
    let dark = row == 3
    let four = row == 5
    surface.overrideUserInterfaceStyle = dark ? .dark : .light
    surface.backgroundColor = dark ? UIColor(white: 0.15, alpha: 1) : host.backgroundColor
    if row == 4 {
      let gradient = CAGradientLayer()
      gradient.frame = surface.bounds
      gradient.startPoint = CGPoint(x: 0, y: 0.5)
      gradient.endPoint = CGPoint(x: 1, y: 0.5)
      gradient.colors = [UIColor.systemBlue.withAlphaComponent(0.4).cgColor,
                         UIColor.systemYellow.withAlphaComponent(0.4).cgColor]
      surface.layer.addSublayer(gradient)
    }
    host.addSubview(surface)
    let bar: UITabBar = row == 0 ? UITabBar() : LensBar()
    if row == 0 {
      let appearance = UITabBarAppearance()
      appearance.configureWithTransparentBackground()
      bar.standardAppearance = appearance
      bar.scrollEdgeAppearance = appearance
    }
    let scale: CGFloat = row == 2 ? 40 / 54 : 1
    let step: CGFloat = row == 2 ? (62 / scale - 8).rounded() : 81
    let slots: CGFloat = four ? 4 : 3
    let width = step * slots + 58
    let slot = UIView(frame: CGRect(x: 0, y: 0, width: width, height: 62))
    slot.center = CGPoint(x: host.bounds.midX, y: 60)
    slot.transform = CGAffineTransform(scaleX: scale, y: scale)
    surface.addSubview(slot)
    bar.frame = slot.bounds
    var names = ["mobile-home", "asta", "layout-grid"]
    if four { names.insert("terminal", at: 2) }
    bar.items = LensSymbols.items(names: names, scale: scale)
    bar.selectedItem = bar.items?[0]
    bar.delegate = self
    bar.tintColor = .label
    bar.unselectedItemTintColor = .label
    bar.tag = row
    slot.addSubview(bar)
    bars.append(bar)
    let marker = UIView(frame: CGRect(x: 8, y: 56, width: 8, height: 8))
    marker.isUserInteractionEnabled = false
    marker.backgroundColor = .systemRed
    surface.addSubview(marker)
    markers.append(marker)
  }

  func tabBar(_ tabBar: UITabBar, didSelect item: UITabBarItem) {
    let colors: [UIColor] = [.systemRed, .systemGreen, .systemBlue, .systemPurple]
    markers[tabBar.tag].backgroundColor = colors[item.tag]
    changes.append("\(tabBar.tag) \(item.tag) \(Date().timeIntervalSince1970)")
    // selectedItem may still be the previous tab during the delegate callback.
    DispatchQueue.main.async { [weak self] in self?.record() }
  }

  private func record() {
    var lines = bars.map { bar in
      let sample = bar as? LensBar
      let selected = bar.selectedItem?.tag ?? -1
      return "bar \(bar.tag) selected \(selected) hides \(sample?.suppressed ?? 0) checks \(sample?.inspections ?? 0)"
    }
    lines.append(contentsOf: changes)
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("lens-report.txt")
    try? lines.joined(separator: "\n").write(to: url, atomically: true, encoding: .utf8)
  }
}
