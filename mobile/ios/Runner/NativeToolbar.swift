import UIKit

/// UIKit owns the actual buttons. Nothing transparent intercepts the press
/// between the user and the glass, or replaces a button while its menu is up.
final class NativeToolbar: UIView {
  let sidebar = UIButton(type: .system)
  let mode = NativeMenuButton(type: .system)
  let voice = UIButton(type: .system)
  let options = NativeMenuButton(type: .system)
  private let group = UIVisualEffectView()
  private var settings = false
  private var asta = false
  private var short = false
  private var scope = ""
  private var action: ((String, String) -> Void)?
  private var descriptors: NSDictionary?
  // Only commands that present a Flutter bottom sheet need a serial handoff.
  private static let sheetActions: Set<String> = [
    "model", "context", "controls", "workspace", "tasks", "find", "rename", "modes", "settings"
  ]

  override init(frame: CGRect) {
    super.init(frame: frame)
    if #available(iOS 26.0, *) {
      var config = UIButton.Configuration.glass()
      config.contentInsets = .zero
      config.baseForegroundColor = .label
      config.cornerStyle = .capsule
      sidebar.configuration = config
      let glass = UIGlassEffect(style: .regular)
      glass.isInteractive = true
      group.effect = glass
    } else {
      group.effect = UIBlurEffect(style: .systemMaterial)
      group.clipsToBounds = true
      group.layer.cornerRadius = 22
      sidebar.layer.cornerRadius = 22
      sidebar.backgroundColor = .secondarySystemBackground
    }
    addSubview(sidebar)
    addSubview(mode)
    addSubview(group)
    group.contentView.addSubview(voice)
    group.contentView.addSubview(options)
    for (button, key) in [(sidebar, "sidebar"), (mode, "modes"),
                          (voice, "voice"), (options, "options")] {
      button.accessibilityIdentifier = "astrion." + key
      button.tintColor = .label
    }
    sidebar.setImage(NativeGlyph.image("align-left", size: 22), for: .normal)
    mode.setTitleColor(.label, for: .normal)
    mode.titleLabel?.font = .systemFont(ofSize: 16, weight: .medium)
    mode.titleLabel?.lineBreakMode = .byTruncatingTail
    voice.setImage(NativeGlyph.image("waveform", size: 18), for: .normal)
    options.setImage(NativeGlyph.image("ellipsis", size: 22), for: .normal)
    sidebar.addTarget(self, action: #selector(pressed(_:)), for: .touchUpInside)
    voice.addTarget(self, action: #selector(pressed(_:)), for: .touchUpInside)
    if #unavailable(iOS 14.0) {
      mode.addTarget(self, action: #selector(pressed(_:)), for: .touchUpInside)
      options.addTarget(self, action: #selector(pressed(_:)), for: .touchUpInside)
    }
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }

  @objc private func pressed(_ sender: UIButton) {
    let id = sender === sidebar ? "sidebar" : sender === mode ? "modes" :
      sender === options ? "options" : settings ? "settings" : "voice"
    action?(scope, id)
  }

  func apply(_ data: [String: Any], style: UIUserInterfaceStyle,
             send: @escaping (String, String) -> Void) {
    action = send
    let next = data as NSDictionary
    // UIKit can reuse the first presentation's traits even when only the
    // enclosing surface changed appearance. Invalidate both menu caches.
    let restyle = overrideUserInterfaceStyle != style
    if !restyle && descriptors == next { return }
    if restyle {
      overrideUserInterfaceStyle = style
      for button in [options, mode] {
        button.overrideUserInterfaceStyle = style
      }
    }
    let old = restyle ? nil : descriptors
    descriptors = next
    let nextScope = data["scope"] as? String ?? ""
    if nextScope != scope || data["more"] as? Bool == true || data["asta"] as? Bool == true {
      options.cancelMenu()
      mode.cancelMenu()
    }
    scope = nextScope
    short = data["short"] as? Bool == true
    let showSettings = data["more"] as? Bool == true
    asta = data["asta"] as? Bool == true
    if showSettings != settings {
      settings = showSettings
      voice.setImage(NativeGlyph.image(settings ? "settings" : "waveform",
                                       size: settings ? 22 : 18), for: .normal)
    }
    voice.tintColor = settings ? .label : data["listening"] as? Bool == true
      ? .systemBlue : data["running"] as? Bool == true ? .secondaryLabel : .label
    sidebar.accessibilityLabel = data["sidebar"] as? String
    voice.accessibilityLabel = data[settings ? "settings" : "voice"] as? String
    mode.accessibilityLabel = data["modes"] as? String
    options.accessibilityLabel = data["options"] as? String
    options.isHidden = settings || asta
    mode.isHidden = settings || asta
    let display = data["display"] as? String ?? ""
    mode.setTitle(display, for: .normal)
    mode.accessibilityValue = display
    if #available(iOS 14.0, *) {
      let token = scope
      for (key, button) in [("actions", options), ("lanes", mode)] {
        let rows = data[key] as? [[String: Any]] ?? []
        let title = key == "actions" ? data["title"] as? String ?? "" : ""
        if old?["scope"] as? String == token && button.menu?.title == title &&
            (old?[key] as? NSArray)?.isEqual(rows) == true { continue }
        button.menu = NativeCommand.menu(title, rows.compactMap(NativeCommand.init),
                                         managedDismissal: Self.sheetActions) { [weak self, weak button] id in
          guard let self, let button, self.scope == token else { return }
          if Self.sheetActions.contains(id) {
            button.openSheetAfterMenu { [weak self, weak button] in
              guard let self, self.scope == token, let button, !button.isHidden,
                    button.window != nil else { return }
              self.action?(token, id)
            }
          } else {
            self.action?(token, id)
          }
        }
        button.showsMenuAsPrimaryAction = true
        if #available(iOS 16.0, *) { button.preferredMenuElementOrder = .fixed }
      }
    }
    setNeedsLayout()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let y = bounds.height - (short ? 59 : 64)
    sidebar.frame = CGRect(x: 18, y: y, width: 44, height: 44)
    let w: CGFloat = settings || asta ? 44 : 92
    group.frame = CGRect(x: bounds.width - w - 18, y: y, width: w, height: 44)
    if #available(iOS 26.0, *) {
      group.cornerConfiguration = .corners(radius: .fixed(22))
    }
    voice.frame = CGRect(x: 0, y: 0, width: w == 44 ? 44 : 46, height: 44)
    options.frame = CGRect(x: 46, y: 0, width: 46, height: 44)
    let indent = min(w + 24, bounds.width / 2)
    mode.frame = CGRect(x: indent, y: y, width: bounds.width - 2 * indent, height: 44)
  }
}
