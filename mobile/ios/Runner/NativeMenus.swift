import Flutter
import UIKit

private let menuChannel = "com.cyjai.astrion.mobile/menus"

enum NativeGlyph {
  static func image(_ name: String, size: CGFloat = 19) -> UIImage? {
    guard !name.isEmpty else { return nil }
    guard let glyph = UIImage(named: "web-" + name) else {
      return UIImage(systemName: name, withConfiguration: UIImage.SymbolConfiguration(pointSize: size))
    }
    let box = CGSize(width: size, height: size)
    return UIGraphicsImageRenderer(size: box).image { _ in
      glyph.draw(in: CGRect(origin: .zero, size: box))
    }.withRenderingMode(.alwaysTemplate)
  }
}

struct NativeCommand {
  let id: String
  let title: String
  let icon: String
  let checked: Bool
  let destructive: Bool
  let divider: Bool

  init?(_ row: [String: Any]) {
    guard let id = row["id"] as? String, let title = row["title"] as? String else { return nil }
    self.id = id
    self.title = title
    icon = row["icon"] as? String ?? ""
    checked = row["checked"] as? Bool ?? false
    destructive = row["danger"] as? Bool ?? false
    divider = row["divider"] as? Bool ?? false
  }

  static func menu(_ title: String, _ items: [NativeCommand],
                   managedDismissal: Set<String> = [],
                   choose: @escaping (String) -> Void) -> UIMenu {
    var groups = [[UIMenuElement]()]
    for entry in items {
      if entry.divider && !groups[groups.count - 1].isEmpty { groups.append([]) }
      var attributes: UIMenuElement.Attributes = entry.destructive ? [.destructive] : []
      if #available(iOS 16.0, *), managedDismissal.contains(entry.id) {
        attributes.insert(.keepsMenuPresented)
      }
      let action = UIAction(
        title: entry.title, image: NativeGlyph.image(entry.icon),
        identifier: UIAction.Identifier(entry.id),
        attributes: attributes, state: entry.checked ? .on : .off
      ) { _ in choose(entry.id) }
      groups[groups.count - 1].append(action)
    }
    let children: [UIMenuElement] = groups.count == 1 ? groups[0] : groups.map {
      UIMenu(title: "", options: .displayInline, children: $0)
    }
    return UIMenu(title: title, children: children)
  }
}

/// Keep the window reserved until UIKit finishes dismissal. willEnd alone
/// does not mean another menu can safely take over the same interaction.
class NativeMenuButton: UIButton {
  private final class Presentation {
    weak var button: NativeMenuButton?
    let configuration: ObjectIdentifier
    let token = UUID().uuidString
    private let events: FlutterMethodChannel?
    var closing = false
    var selected = false
    var dismissRequested = false
    var afterDismissal: (() -> Void)?

    init(_ button: NativeMenuButton, _ configuration: UIContextMenuConfiguration, in window: UIWindow) {
      self.button = button
      self.configuration = ObjectIdentifier(configuration)
      let controller = window.rootViewController as? FlutterViewController
      events = controller.map { FlutterMethodChannel(name: menuChannel, binaryMessenger: $0.binaryMessenger) }
    }

    func notify(_ event: String) {
      events?.invokeMethod(event, arguments: token)
    }
  }

  private static let presentations = NSMapTable<UIWindow, Presentation>.weakToStrongObjects()
  private weak var presentingWindow: UIWindow?

  static func canPresent(in window: UIWindow) -> Bool {
    guard let current = presentations.object(forKey: window) else { return true }
    return !current.closing && current.button?.window !== window
  }

  @available(iOS 14.0, *)
  override func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
      configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
    guard let window, Self.canPresent(in: window) else { return nil }
    return super.contextMenuInteraction(interaction, configurationForMenuAtLocation: location)
  }

  @available(iOS 14.0, *)
  override func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
      willDisplayMenuFor configuration: UIContextMenuConfiguration,
      animator: UIContextMenuInteractionAnimating?) {
    super.contextMenuInteraction(interaction, willDisplayMenuFor: configuration, animator: animator)
    guard let window else { return }
    presentingWindow = window
    let current = Presentation(self, configuration, in: window)
    Self.presentations.setObject(current, forKey: window)
    current.notify("opened")
  }

  @available(iOS 14.0, *)
  override func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
      willEndFor configuration: UIContextMenuConfiguration,
      animator: UIContextMenuInteractionAnimating?) {
    super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
    guard let window = presentingWindow,
          let current = Self.presentations.object(forKey: window),
          current.button === self, current.configuration == ObjectIdentifier(configuration),
          !current.closing else { return }
    current.closing = true
    current.notify("closing")
    let finish: () -> Void = { [weak window] in
      current.notify("closed")
      let pending = current.afterDismissal
      current.afterDismissal = nil
      guard let window, NativeMenuButton.presentations.object(forKey: window) === current else { return }
      NativeMenuButton.presentations.removeObject(forKey: window)
      if current.button?.window === window { pending?() }
    }
    if let animator { animator.addCompletion(finish) }
    else { DispatchQueue.main.async(execute: finish) }
  }

  // Release only this presentation before starting the Flutter sheet. UIKit
  // handles dismissal on older systems and animates outside taps as usual.
  @available(iOS 14.0, *)
  func openSheetAfterMenu(_ action: @escaping () -> Void) {
    guard let window, let current = Self.presentations.object(forKey: window),
          current.button === self, !current.selected, !current.dismissRequested else { return }
    current.selected = true
    current.afterDismissal = action
    if #available(iOS 16.0, *), !current.closing {
      current.dismissRequested = true
      UIView.performWithoutAnimation { contextMenuInteraction?.dismissMenu() }
    }
  }

  func cancelMenu() {
    if let window = presentingWindow,
       let current = Self.presentations.object(forKey: window), current.button === self {
      current.afterDismissal = nil
      if current.closing || current.dismissRequested { return }
      current.dismissRequested = true
    }
    if #available(iOS 14.0, *) { contextMenuInteraction?.dismissMenu() }
  }

  static func dismiss(in window: UIWindow?, outside token: String? = nil) {
    guard let window, let current = presentations.object(forKey: window),
          let button = current.button, button.window === window else { return }
    // A page touch can arrive after the user selected a command or opened
    // another menu. Only explicit cancellation can revoke a pending action.
    if let token {
      guard token == current.token, !current.closing, !current.selected else { return }
    }
    if current.closing {
      current.afterDismissal = nil
    } else {
      button.cancelMenu()
    }
  }
}

// Transient anchors avoid a separate hybrid platform view for every row.
@available(iOS 17.4, *)
final class MenuAnchor: NativeMenuButton {
  private var selection: String?
  private var completion: ((String?) -> Void)?
  private(set) var presented = false

  func present(in host: UIView, source: CGRect, dark: Bool, title: String,
               commands: [NativeCommand], then: @escaping (String?) -> Void) {
    completion = then
    frame = source
    overrideUserInterfaceStyle = dark ? .dark : .light
    accessibilityElementsHidden = true
    showsMenuAsPrimaryAction = true
    menu = NativeCommand.menu(title, commands) { [weak self] in self?.selection = $0 }
    preferredMenuElementOrder = .fixed
    host.addSubview(self)
    layoutIfNeeded()
    performPrimaryAction()
    // UIKit can decline presentation during deactivation or another modal.
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { [weak self] in
      if let self, !self.presented { self.finish() }
    }
  }

  override func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
      willDisplayMenuFor configuration: UIContextMenuConfiguration,
      animator: UIContextMenuInteractionAnimating?) {
    super.contextMenuInteraction(interaction, willDisplayMenuFor: configuration, animator: animator)
    presented = true
  }

  override func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
      willEndFor configuration: UIContextMenuConfiguration,
      animator: UIContextMenuInteractionAnimating?) {
    super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
    if let animator {
      animator.addCompletion { [weak self] in self?.finish() }
    } else {
      DispatchQueue.main.async { [weak self] in self?.finish() }
    }
  }

  override func cancelMenu() {
    selection = nil
    super.cancelMenu()
    if !presented { finish() }
  }

  private func finish() {
    let callback = completion
    completion = nil
    removeFromSuperview()
    callback?(selection)
  }
}

final class NativeMenus {
  private var channel: FlutterMethodChannel?
  private weak var active: UIButton?
  private weak var actionSheet: UIAlertController?
  private var request: Int?
  private var completion: FlutterResult?

  private func finish(_ id: Int, choice: String?) {
    guard request == id else { return }
    let reply = completion
    completion = nil
    request = nil
    active = nil
    actionSheet = nil
    reply?(choice)
  }

  func dismiss(in window: UIWindow?, matching id: Int? = nil) {
    if id == nil && active == nil { NativeMenuButton.dismiss(in: window) }
    guard let request, id == nil || id == request else { return }
    if #available(iOS 17.4, *) { (active as? MenuAnchor)?.cancelMenu() }
    actionSheet?.dismiss(animated: true)
    finish(request, choice: nil)
  }

  func register(_ controller: FlutterViewController?) {
    guard let controller else { return }
    let channel = FlutterMethodChannel(name: menuChannel, binaryMessenger: controller.binaryMessenger)
    self.channel = channel
    channel.setMethodCallHandler { [weak self, weak controller] call, result in
      guard let self, let controller, let options = call.arguments as? [String: Any]
      else { result(FlutterMethodNotImplemented); return }
      if call.method == "dismissOutside" {
        if self.active == nil, let token = options["presentation"] as? String {
          NativeMenuButton.dismiss(in: controller.view.window, outside: token)
        }
        result(nil)
        return
      }
      if call.method == "dismiss" {
        self.dismiss(in: controller.view.window, matching: options["request"] as? Int)
        result(nil)
        return
      }
      guard call.method == "present", let id = options["request"] as? Int,
            let frame = options["source"] as? [Double], frame.count == 4,
            let rows = options["items"] as? [[String: Any]]
      else { result(FlutterMethodNotImplemented); return }
      let source = CGRect(x: frame[0], y: frame[1], width: frame[2], height: frame[3])
        .intersection(controller.view.bounds)
      let entries = rows.compactMap(NativeCommand.init)
      guard self.request == nil, !entries.isEmpty, !source.isEmpty,
            let window = controller.view.window, NativeMenuButton.canPresent(in: window),
            controller.presentedViewController == nil
      else { result(nil); return }
      self.request = id
      self.completion = result
      let title = options["title"] as? String ?? ""
      let dark = options["dark"] as? Bool ?? false
      if #available(iOS 17.4, *) {
        let anchor = MenuAnchor(type: .custom)
        self.active = anchor
        anchor.present(in: controller.view, source: source, dark: dark, title: title,
                       commands: entries) { [weak self] choice in
          self?.finish(id, choice: choice)
        }
      } else {
        let sheet = UIAlertController(title: title.isEmpty ? nil : title,
                                      message: nil, preferredStyle: .actionSheet)
        self.actionSheet = sheet
        sheet.overrideUserInterfaceStyle = dark ? .dark : .light
        for entry in entries {
          sheet.addAction(UIAlertAction(title: entry.title,
            style: entry.destructive ? .destructive : .default) { [weak self] _ in self?.finish(id, choice: entry.id) })
        }
        sheet.addAction(UIAlertAction(title: options["cancel"] as? String,
                                      style: .cancel) { [weak self] _ in self?.finish(id, choice: nil) })
        sheet.popoverPresentationController?.sourceView = controller.view
        sheet.popoverPresentationController?.sourceRect = source
        controller.present(sheet, animated: true)
      }
    }
  }
}
