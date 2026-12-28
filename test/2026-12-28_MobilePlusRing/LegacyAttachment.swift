import UIKit

/// A menu action can open another controller (camera, Files, Photos). Wait for
/// UIKit to finish returning the menu to its button before presenting it.
private final class ComposerMenuButton: NativeMenuButton {
  var onOpen: (() -> Void)?
  var selection: (() -> Void)?

  override func cancelMenu() {
    selection = nil
    super.cancelMenu()
  }

  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    bounds.insetBy(dx: -4, dy: -4).contains(point)
  }

  @available(iOS 14.0, *)
  override func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
      willDisplayMenuFor configuration: UIContextMenuConfiguration,
      animator: UIContextMenuInteractionAnimating?) {
    super.contextMenuInteraction(interaction, willDisplayMenuFor: configuration, animator: animator)
    selection = nil
    onOpen?()
  }

  @available(iOS 14.0, *)
  override func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
      willEndFor configuration: UIContextMenuConfiguration,
      animator: UIContextMenuInteractionAnimating?) {
    super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
    let finish: () -> Void = { [weak self] in
      guard let self else { return }
      let action = self.selection
      self.selection = nil
      if self.window != nil { action?() }
    }
    if let animator { animator.addCompletion(finish) }
    else { DispatchQueue.main.async(execute: finish) }
  }
}

final class AttachmentButton: NativeSurface {
  private let source = ComposerMenuButton(type: .system)
  private var scope = ""

  override init(frame: CGRect) {
    super.init(frame: frame)
    let glyph = NativeGlyph.image("plus", size: 23)
    if #available(iOS 15.0, *) {
      var config = UIButton.Configuration.plain()
      config.image = glyph
      config.contentInsets = .zero
      config.baseForegroundColor = .label
      source.configuration = config
    } else {
      source.tintColor = .label
      source.setImage(glyph, for: .normal)
    }
    source.accessibilityIdentifier = "astrion.attach"
    source.onOpen = { [weak self] in
      guard let self else { return }
      self.send?(self.scope, "open")
    }
    source.addTarget(self, action: #selector(pick), for: .touchUpInside)
    addSubview(source)
  }

  required init?(coder: NSCoder) { fatalError("Programmatic view") }

  @objc private func pick() {
    if #available(iOS 14.0, *), source.menu != nil { return }
    send?(scope, "pick")
  }

  override func apply(_ options: [String: Any]) {
    guard let data = options["control"] as? [String: Any] else { return }
    overrideUserInterfaceStyle = options["dark"] as? Bool == true ? .dark : .light
    let next = data["scope"] as? String ?? ""
    if next != scope || data["enabled"] as? Bool != true { source.cancelMenu() }
    scope = next
    source.accessibilityLabel = data["label"] as? String
    source.isEnabled = data["enabled"] as? Bool == true
    guard #available(iOS 14.0, *) else { return }
    let commands = (data["items"] as? [[String: Any]] ?? []).compactMap(NativeCommand.init)
    let token = scope
    source.menu = commands.isEmpty ? nil : NativeCommand.menu("", commands) { [weak self] id in
      self?.source.selection = { [weak self] in self?.send?(token, id) }
    }
    source.showsMenuAsPrimaryAction = !commands.isEmpty
    if #available(iOS 16.0, *) { source.preferredMenuElementOrder = .fixed }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    source.frame = bounds.insetBy(dx: 4, dy: 4)
  }

}
