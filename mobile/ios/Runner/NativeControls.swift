import UIKit

final class NativeSwitch: NativeSurface {
  let toggle = UISwitch()
  private var scope = ""

  override init(frame: CGRect) {
    super.init(frame: frame)
    toggle.addTarget(self, action: #selector(changed), for: .valueChanged)
    addSubview(toggle)
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }

  @objc private func changed() {
    send?(scope, toggle.isOn ? "on" : "off")
  }

  override func apply(_ options: [String: Any]) {
    guard let data = options["control"] as? [String: Any] else { return }
    overrideUserInterfaceStyle = options["dark"] as? Bool == true ? .dark : .light
    let id = data["scope"] as? String ?? ""
    let animate = scope == id && window != nil && data["still"] as? Bool != true
    scope = id
    toggle.accessibilityLabel = data["label"] as? String
    toggle.accessibilityIdentifier = "astrion.switch." + id
    toggle.isEnabled = data["enabled"] as? Bool == true
    let value = data["value"] as? Bool == true
    if value != toggle.isOn { toggle.setOn(value, animated: animate) }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    toggle.sizeToFit()
    toggle.center = CGPoint(x: bounds.midX, y: bounds.midY)
  }
}

/// UIKit tracks the finger and renders the system's selection lens. The
/// surrounding Flutter listener owns the axis lock, commit and accessibility.
/// In particular, a transient UIKit selection must never submit a second edit.
final class EffortControl: NativeSurface {
  let segments = UISegmentedControl(items: [])
  private var titles: [String] = []
  private var labelWidth: CGFloat = 0
  private var fontSize: CGFloat = 0
  private var pulling = false

  override init(frame: CGRect) {
    super.init(frame: frame)
    segments.apportionsSegmentWidthsByContent = false
    segments.semanticContentAttribute = .forceLeftToRight
    segments.accessibilityElementsHidden = true
    segments.tintColor = .label
    addSubview(segments)
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }

  override func apply(_ options: [String: Any]) {
    guard let data = options["control"] as? [String: Any],
          let labels = data["labels"] as? [String], !labels.isEmpty else { return }
    overrideUserInterfaceStyle = options["dark"] as? Bool == true ? .dark : .light
    if titles != labels {
      titles = labels
      segments.removeAllSegments()
      let font = UIFont.systemFont(ofSize: 14.5, weight: .semibold)
      labelWidth = 1
      for (i, title) in titles.enumerated() {
        segments.insertSegment(withTitle: title, at: i, animated: false)
        labelWidth = max(labelWidth, (title as NSString).size(withAttributes: [.font: font]).width)
      }
      fontSize = 0
      setNeedsLayout()
    }
    let vertical = data["pulling"] as? Bool == true
    if vertical && !pulling { segments.cancelTracking(with: nil) }
    pulling = vertical
    segments.isEnabled = data["enabled"] as? Bool == true
    let index = data["index"] as? Int ?? UISegmentedControl.noSegment
    let selected = titles.indices.contains(index) ? index : UISegmentedControl.noSegment
    if segments.selectedSegmentIndex != selected { segments.selectedSegmentIndex = selected }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard !titles.isEmpty, bounds.width > 0 else { return }
    let span = bounds.width / CGFloat(titles.count)
    let size = max(10, min(14.5, 14.5 * (span - 10) / labelWidth))
    if abs(size - fontSize) > 0.01 {
      fontSize = size
      segments.setTitleTextAttributes([.font: UIFont.systemFont(ofSize: size, weight: .medium)], for: .normal)
      segments.setTitleTextAttributes([.font: UIFont.systemFont(ofSize: size, weight: .semibold)], for: .selected)
    }
    // The remaining eight points are for the Swarm pull indicator.
    segments.frame = CGRect(x: 0, y: 0, width: bounds.width, height: min(44, bounds.height))
  }
}
