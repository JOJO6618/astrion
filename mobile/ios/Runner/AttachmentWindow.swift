import Flutter
import UIKit

// Flutter reorders platform views and overlay surfaces when the keyboard
// moves. Keep the picker outside that hierarchy, including its hit testing.
private final class AttachmentOverlay: UIWindow {
  // The composer keeps the key window. A presented system picker can still
  // accept text in its own search field.
  @available(iOS 15.0, *)
  override var canBecomeKey: Bool { rootViewController?.presentedViewController != nil }
}

// One channel per transaction. Stale layout updates cannot reach a later picker.
final class AttachmentPresenter {
  static let channelName = "com.cyjai.astrion.mobile/attachments"
  private weak var host: FlutterViewController?
  private var channel: FlutterMethodChannel?
  private var active: AttachmentOverlay?

  func register(_ controller: FlutterViewController?) {
    guard let controller else { return }
    host = controller
    let channel = FlutterMethodChannel(name: Self.channelName, binaryMessenger: controller.binaryMessenger)
    self.channel = channel
    channel.setMethodCallHandler { [weak self] call, reply in
      guard call.method == "open", let self, let host = self.host,
            let owner = host.viewIfLoaded?.window, host.presentedViewController == nil,
            self.active == nil, let options = call.arguments as? [String: Any],
            let token = options["id"] as? String, !token.isEmpty else {
        reply(FlutterError(code: "picker_busy", message: nil, details: nil))
        return
      }
      let events = FlutterMethodChannel(name: Self.channelName + "/" + token, binaryMessenger: host.binaryMessenger)
      let tray = AttachmentWindow(options: options, events: events)
      let overlay: AttachmentOverlay
      if let scene = owner.windowScene {
        overlay = AttachmentOverlay(windowScene: scene)
      } else {
        // Apps using the application delegate lifecycle can have no scene.
        overlay = AttachmentOverlay(frame: owner.frame)
      }
      self.active = overlay
      tray.done = { [weak self, weak owner, weak overlay] in
        guard let self, let overlay, self.active === overlay else { return }
        let restoreFocus = overlay.isKeyWindow
        overlay.isHidden = true
        overlay.rootViewController = nil
        self.active = nil
        if restoreFocus, let owner, !owner.isHidden { owner.makeKey() }
        reply(nil)
      }
      overlay.backgroundColor = .clear
      overlay.isOpaque = false
      overlay.windowLevel = UIWindow.Level(rawValue: owner.windowLevel.rawValue + 1)
      overlay.rootViewController = tray
      // Showing a non-key window leaves the first responder in Flutter.
      overlay.isHidden = false
    }
  }
}

struct AttachmentTheme {
  let dark: Bool
  let chinese: Bool
  let still: Bool
  let haptics: Bool
  let imagesOnly: Bool
  let limit: Int
  var cell: UIColor { dark ? UIColor(white: 0.174, alpha: 1) : .white }
  var ink: UIColor { dark ? UIColor(white: 0.962, alpha: 1) : UIColor(white: 0.065, alpha: 1) }
  var wash: UIColor { ink.withAlphaComponent(dark ? 0.115 : 0.065) }
  var tint: UIColor { UIColor(red: dark ? 0.176 : 0, green: dark ? 0.706 : 0.647, blue: dark ? 1 : 0.965, alpha: 1) }
  func text(_ zh: String, _ en: String) -> String { chinese ? zh : en }
  func tap() { if haptics { UIImpactFeedbackGenerator(style: .light).impactOccurred() } }
  init(_ options: [String: Any]) {
    dark = options["dark"] as? Bool == true
    chinese = options["zh"] as? Bool == true
    still = UIAccessibility.isReduceMotionEnabled || options["still"] as? Bool == true
    haptics = options["haptics"] as? Bool == true
    imagesOnly = options["imagesOnly"] as? Bool == true
    limit = max(0, options["limit"] as? Int ?? 0)
  }
}

extension CGRect {
  init?(attachment value: Any?) {
    guard let v = value as? [NSNumber], v.count == 4,
          v.allSatisfy({ $0.doubleValue.isFinite }), v[2].doubleValue > 0, v[3].doubleValue > 0 else { return nil }
    self.init(x: v[0].doubleValue, y: v[1].doubleValue, width: v[2].doubleValue, height: v[3].doubleValue)
  }
}

final class AttachmentAction: UIControl {
  let label = UILabel()
  let icon = UIImageView()
  let plate = MaterialSurface(frame: .zero)
  let spinner = UIActivityIndicatorView(style: .medium)
  private let theme: AttachmentTheme
  private let menu: Bool
  private let handler: () -> Void
  var loading = false {
    didSet {
      label.isHidden = loading
      icon.isHidden = loading
      loading ? spinner.startAnimating() : spinner.stopAnimating()
      isEnabled = !loading
    }
  }

  init(_ theme: AttachmentTheme, _ title: String, symbol: String? = nil,
       menu: Bool = false, handler: @escaping () -> Void) {
    self.theme = theme
    self.menu = menu
    self.handler = handler
    super.init(frame: .zero)
    isAccessibilityElement = true
    accessibilityTraits = .button
    label.font = .systemFont(ofSize: menu ? 17.4 : 15.5, weight: .medium)
    label.textAlignment = menu ? .left : .center
    label.textColor = menu ? theme.ink : .white
    label.adjustsFontSizeToFitWidth = true
    label.minimumScaleFactor = 0.78
    icon.contentMode = .scaleAspectFit
    icon.tintColor = menu ? theme.ink : .white
    spinner.color = label.textColor
    [plate, label, icon, spinner].forEach { $0.isUserInteractionEnabled = false; addSubview($0) }
    if menu { plate.backgroundColor = theme.wash; plate.layer.cornerRadius = 20.5 }
    configure(title, symbol: symbol)
    addTarget(self, action: #selector(pressed), for: .touchUpInside)
  }

  required init?(coder: NSCoder) { fatalError() }

  func configure(_ title: String, symbol: String? = nil, primary: Bool = false) {
    accessibilityLabel = title
    label.text = menu || symbol == nil ? title : nil
    icon.image = symbol.flatMap { UIImage(systemName: $0, withConfiguration: UIImage.SymbolConfiguration(pointSize: 19, weight: .regular)) }
    if !menu {
      plate.apply(["kind": "glass", "dark": theme.dark, "radius": 20.5,
                   "tint": NSNumber(value: primary ? (theme.dark ? 0xff2db4ff : 0xff00a5f6) : 0x73000000)])
    }
    setNeedsLayout()
  }

  var preferredWidth: CGFloat { max(46, ceil(label.intrinsicContentSize.width) + 37) }

  override var isHighlighted: Bool {
    didSet {
      guard !theme.still else { return }
      UIView.animate(withDuration: 0.13, delay: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
        self.transform = self.isHighlighted ? CGAffineTransform(scaleX: 0.965, y: 0.965) : .identity
      }
    }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    if menu {
      plate.frame = CGRect(x: 21.75, y: bounds.midY - 20.5, width: 41, height: 41)
      label.frame = CGRect(x: 77.85, y: 0.35, width: max(0, bounds.width - 96), height: bounds.height)
    } else {
      let w = icon.image == nil ? bounds.width : 41
      plate.frame = CGRect(x: bounds.midX - w / 2, y: bounds.midY - 20.5, width: w, height: 41)
      label.frame = bounds.insetBy(dx: 10, dy: 0)
    }
    icon.frame = CGRect(x: plate.center.x - 10, y: plate.center.y - 10, width: 20, height: 20)
    spinner.center = CGPoint(x: bounds.midX, y: bounds.midY)
  }

  @objc private func pressed() { theme.tap(); handler() }
}

final class AttachmentWindow: UIViewController {
  let events: FlutterMethodChannel
  let theme: AttachmentTheme
  let options: [String: Any]
  let store = AttachmentFileStore()
  let album: AttachmentLibrary
  var done: (() -> Void)?
  var busy = false
  private(set) var closing = false
  var committed = false
  var landing: AttachmentLanding?
  var destinations: [[String: Any]] = []
  var keyboardTop = CGFloat.infinity
  private var anchor: CGRect
  private var hasOpened = false
  private var transition: UIViewPropertyAnimator?
  private let glass = MaterialSurface(frame: .zero)
  let container = UIView()
  private let menu = UIView()
  private let outside = UIButton(type: .custom)
  private let notice = UILabel()
  private var noticeWork: DispatchWorkItem?
  private(set) var pane: UIViewController?
  private var rows = [AttachmentAction]()
  private var openingCamera = false

  init(options: [String: Any], events: FlutterMethodChannel) {
    self.events = events
    self.options = options
    theme = AttachmentTheme(options)
    album = AttachmentLibrary(imagesOnly: theme.imagesOnly)
    anchor = CGRect(attachment: options["anchor"]) ?? CGRect(x: 22, y: 600, width: 44, height: 44)
    super.init(nibName: nil, bundle: nil)
    overrideUserInterfaceStyle = theme.dark ? .dark : .light
    events.setMethodCallHandler { [weak self] call, reply in
      guard let self else { reply(nil); return }
      switch call.method {
      case "cancel": self.close(immediate: true)
      case "anchor":
        if let frame = CGRect(attachment: call.arguments) {
          self.anchor = frame
          if self.pane == nil && !self.closing { self.view.setNeedsLayout() }
        }
      case "targets": self.destinations = call.arguments as? [[String: Any]] ?? []
      default: reply(FlutterMethodNotImplemented); return
      }
      reply(nil)
    }
  }

  required init?(coder: NSCoder) { fatalError() }

  private func detach() {
    let completed = done
    done = nil
    completed?()
  }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .clear
    view.accessibilityViewIsModal = true
    outside.accessibilityLabel = theme.text("关闭", "Close")
    outside.addTarget(self, action: #selector(dismissOutside), for: .touchUpInside)
    view.addSubview(outside)
    container.clipsToBounds = true
    container.layer.cornerCurve = .continuous
    view.addSubview(container)
    container.addSubview(glass)
    glass.autoresizingMask = [.flexibleHeight, .flexibleWidth]
    container.addSubview(menu)
    rows = [
      AttachmentAction(theme, theme.text("相机", "Camera"), symbol: "camera", menu: true) { [weak self] in self?.openCamera() },
      AttachmentAction(theme, theme.text("照片", "Photos"), symbol: "photo", menu: true) { [weak self] in self?.openGallery() },
      AttachmentAction(theme, theme.text("文件", "Files"), symbol: "paperclip", menu: true) { [weak self] in self?.openDocuments() },
    ]
    for (i, row) in rows.enumerated() {
      row.accessibilityIdentifier = ["attachment-camera", "attachment-photos", "attachment-files"][i]
      menu.addSubview(row)
    }
    container.accessibilityIdentifier = "attachment-surface"
    notice.backgroundColor = theme.cell
    notice.textColor = theme.ink
    notice.font = .preferredFont(forTextStyle: .subheadline)
    notice.textAlignment = .center
    notice.numberOfLines = 2
    notice.layer.cornerRadius = 19
    notice.clipsToBounds = true
    notice.alpha = 0
    view.addSubview(notice)
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(keyboardChanged(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
    center.addObserver(self, selector: #selector(resume), name: UIApplication.didBecomeActiveNotification, object: nil)
    center.addObserver(self, selector: #selector(pause), name: UIApplication.didEnterBackgroundNotification, object: nil)
    album.prewarm()
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    guard !hasOpened, !closing else { return }
    hasOpened = true
    let target = menuRect
    layoutMenu()
    setShell(anchor, radius: anchor.height / 2)
    menu.autoresizingMask = []
    menu.frame = localFrame(target, inside: anchor)
    menu.alpha = 0
    animate(0.292, .init(0.16, 1), .init(0.56, 1.062)) {
      self.setShell(target, radius: 41)
      self.menu.frame = self.container.bounds
      self.menu.alpha = 1
    }
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    outside.frame = view.bounds
    notice.frame = CGRect(x: 22, y: view.safeAreaInsets.top + 18, width: max(1, view.bounds.width - 44), height: 54)
    guard hasOpened, transition == nil, !closing, !committed else { return }
    layoutMenu()
    setShell(pane == nil ? menuRect : panelRect, radius: pane == nil ? 41 : 40)
    if let pane { pane.view.frame = container.bounds }
    menu.center = middle
  }

  var bottomInset: CGFloat { view.safeAreaInsets.bottom }
  var middle: CGPoint { CGPoint(x: container.bounds.midX, y: container.bounds.midY) }
  var menuRect: CGRect {
    let safe = view.safeAreaInsets, size = view.bounds.size
    let w = min(261, max(1, size.width - safe.left - safe.right - 22))
    let h = min(212, max(1, size.height - safe.top - safe.bottom - 16))
    let left = min(max(safe.left + 10, anchor.minX), size.width - safe.right - w - 10)
    let bottom = max(safe.top + h + 8, min(anchor.maxY, min(size.height - safe.bottom, keyboardTop) - 6))
    return CGRect(x: left, y: bottom - h, width: w, height: h)
  }
  var panelRect: CGRect {
    let safe = view.safeAreaInsets, size = view.bounds.size
    let available = max(1, size.width - safe.left - safe.right - 22)
    let h = min(size.height - safe.top - 22, max(1, min(available, 520) - 2) * 4 / 3)
    let w = min(available, max(310, h * 0.75 + 2))
    return CGRect(x: safe.left + 11 + (available - w) / 2, y: size.height - h - 12, width: w, height: h)
  }

  private func layoutMenu() {
    menu.bounds = CGRect(origin: .zero, size: menuRect.size)
    let row = (menu.bounds.height - 22) / 3
    for (i, action) in rows.enumerated() {
      action.frame = CGRect(x: 0, y: 11.5 + CGFloat(i) * row, width: menu.bounds.width, height: row)
    }
  }

  private func setShell(_ rect: CGRect, radius: CGFloat) {
    container.frame = rect
    container.layer.cornerRadius = radius
    glass.frame = container.bounds
    glass.apply(["kind": "glass", "dark": theme.dark, "radius": radius])
    glass.layoutIfNeeded()
  }

  // Animate the rounded viewport, not the contents. Both pages keep their
  // natural size and position in window coordinates as the viewport moves.
  private func localFrame(_ page: CGRect, inside viewport: CGRect) -> CGRect {
    page.offsetBy(dx: -viewport.minX, dy: -viewport.minY)
  }

  private func animate(_ duration: Double, _ a: CGPoint, _ b: CGPoint,
                       changes: @escaping () -> Void, then: (() -> Void)? = nil) {
    if theme.still { changes(); then?(); return }
    let animator = UIViewPropertyAnimator(duration: duration, controlPoint1: a, controlPoint2: b, animations: changes)
    transition = animator
    animator.addCompletion { [weak self] _ in
      self?.transition = nil
      then?()
      self?.view.setNeedsLayout()
    }
    animator.startAnimation()
  }

  func openGallery() {
    guard !busy, !closing, pane == nil else { return }
    expand(AttachmentGallery(host: self))
  }

  func openCamera() {
    guard !openingCamera, !busy, !closing, pane == nil else { return }
    openingCamera = true
    check(images: 1, videos: 0) { [weak self] allowed in
      guard let self else { return }
      self.openingCamera = false
      if allowed && self.pane == nil && !self.closing { self.expand(AttachmentCamera(host: self)) }
    }
  }

  private func finishTransition() {
    if let anim = transition, anim.state == .active {
      anim.stopAnimation(false)
      anim.finishAnimation(at: .end)
    }
  }

  private func expand(_ page: UIViewController) {
    finishTransition()
    events.invokeMethod("unfocus", arguments: nil)
    let start = container.frame, rect = panelRect
    pane = page
    addChild(page)
    // UIViewController's root view defaults to flexible width and height. If
    // left enabled, UIKit adds the shell's growth to the final grid size.
    page.view.autoresizingMask = []
    page.view.frame = localFrame(rect, inside: start)
    page.view.alpha = 0
    container.insertSubview(page.view, belowSubview: menu)
    page.didMove(toParent: self)
    page.view.setNeedsLayout()
    page.view.layoutIfNeeded()
    menu.isUserInteractionEnabled = false
    let fade = theme.still ? 0.0 : 0.085
    UIView.animate(withDuration: fade, delay: 0, options: [.beginFromCurrentState, .curveEaseOut]) {
      self.menu.alpha = 0
    }
    animate(0.337, .init(0.283, 0.796), .init(0.297, 0.959)) {
      self.setShell(rect, radius: 40)
      page.view.frame = self.container.bounds
      page.view.alpha = 1
      self.menu.frame = self.localFrame(start, inside: rect)
    } then: { [weak self] in
      self?.menu.isHidden = true
      UIAccessibility.post(notification: .screenChanged, argument: nil)
    }
  }

  func fadeGallery() {
    guard let gallery = pane as? AttachmentGallery else { return }
    // The opaque gallery completely covers the menu glass. Fade the page in
    // place, independently of keyboard layout and the flying thumbnails.
    glass.isHidden = true
    gallery.depart()
    UIView.animate(withDuration: 0.110, delay: 0, options: [.curveLinear, .beginFromCurrentState]) {
      gallery.view.alpha = 0
    }
  }

  func back() {
    guard !closing, !committed, let page = pane else { return }
    finishTransition()
    abortRead()
    (page as? AttachmentCamera)?.stopCamera()
    page.view.isUserInteractionEnabled = false
    let start = container.frame, target = menuRect
    menu.isHidden = false
    layoutMenu()
    menu.frame = localFrame(target, inside: start)
    animate(0.33, .init(0.35, 0), .init(0.25, 1)) {
      self.setShell(target, radius: 41)
      page.view.alpha = 0
      page.view.frame = self.localFrame(start, inside: target)
      self.menu.frame = self.container.bounds
      self.menu.alpha = 1
    } then: {
      page.willMove(toParent: nil)
      page.view.removeFromSuperview()
      page.removeFromParent()
      self.pane = nil
      self.menu.isUserInteractionEnabled = true
      UIAccessibility.post(notification: .screenChanged, argument: self.rows.first)
    }
  }

  @objc private func keyboardChanged(_ note: Notification) {
    guard let rect = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
    keyboardTop = view.convert(rect, from: nil).minY
    if pane == nil && !closing && !committed { view.setNeedsLayout() }
  }
  @objc private func pause() { album.clearCache() }
  @objc private func resume() {
    guard !closing, !committed else { return }
    album.prewarm()
    (pane as? AttachmentGallery)?.refresh()
  }
  @objc private func dismissOutside() { if !committed { close() } }
  override func accessibilityPerformEscape() -> Bool {
    if pane == nil { dismissOutside() } else { back() }
    return true
  }

  func show(_ message: String) {
    noticeWork?.cancel()
    notice.text = message
    notice.alpha = 1
    UIAccessibility.post(notification: .announcement, argument: message)
    let hide = DispatchWorkItem { [weak self] in self?.notice.alpha = 0 }
    noticeWork = hide
    DispatchQueue.main.asyncAfter(deadline: .now() + 2.5, execute: hide)
  }

  var ticket = 0
  func abortRead() {
    ticket += 1
    busy = false
    rows.last?.loading = false
    (pane as? AttachmentGallery)?.pending(false)
    (pane as? AttachmentCamera)?.pending(false)
  }
  func close(immediate: Bool = false) {
    guard !closing else { return }
    closing = true
    finishTransition()
    abortRead()
    (pane as? AttachmentCamera)?.stopCamera()
    landing?.stop()
    landing = nil
    album.clearCache()
    outside.isEnabled = false
    let finish = { [weak self] in
      guard let self else { return }
      self.events.setMethodCallHandler(nil)
      self.store.remove()
      if let picker = self.presentedViewController, picker.presentingViewController != nil {
        picker.dismiss(animated: false) { [weak self] in self?.detach() }
      } else {
        self.detach()
      }
    }
    if immediate || committed || presentedViewController != nil { finish(); return }
    let start = container.frame, target = anchor
    let content = pane?.view ?? menu
    animate(0.228, .init(0.61, 0), .init(0.727, 0.8)) {
      self.setShell(target, radius: target.height / 2)
      content.frame = self.localFrame(start, inside: target)
      content.alpha = 0
    } then: { finish() }
  }
}

private extension CGPoint {
  init(_ x: CGFloat, _ y: CGFloat) { self.init(x: x, y: y) }
}
