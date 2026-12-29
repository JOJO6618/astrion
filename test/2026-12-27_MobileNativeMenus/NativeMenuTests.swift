import XCTest
import UIKit
@testable import Runner

final class NativeMenuTests: XCTestCase {
  // Attachment selection is covered by the shared Flutter picker tests.
  @MainActor
  func testNativeTabDockSeparatesLensWidthFromPitch() throws {
    guard #available(iOS 26.0, *),
          let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
    else { throw XCTSkip("Requires the iOS 26 tab bar in a window scene") }
    let window = UIWindow(windowScene: scene)
    window.rootViewController = UIViewController()
    window.isHidden = false
    defer { window.isHidden = true }
    let dock = NativeTabDock(frame: .zero)
    window.rootViewController?.view.addSubview(dock)
    for (count, pitch) in [(3, 81), (4, 81), (4, 77), (4, 64), (3, 81)] {
      let names = count == 4 ? ["mobile-home", "asta", "terminal", "layout-grid"]
                             : ["mobile-home", "asta", "layout-grid"]
      let items = names.map { ["id": $0, "label": $0, "icon": $0] }
      dock.bounds.size = CGSize(width: CGFloat(count * pitch + 32), height: 78)
      dock.center = CGPoint(x: window.bounds.midX, y: window.bounds.midY)
      for index in 0..<count {
        dock.apply(["control": ["items": items, "index": index, "cellWidth": pitch,
                                 "still": true, "scope": "test"] as [String: Any]])
        dock.layoutIfNeeded()
        let bar = try XCTUnwrap(dock.subviews.flatMap { $0.subviews }.compactMap { $0 as? UITabBar }.first)
        bar.setNeedsLayout()
        bar.layoutIfNeeded()
        let lenses = bar.subviews.flatMap { $0.subviews }.filter {
          $0.bounds.width < 140 && $0.bounds.height > 24 && !$0.subviews.isEmpty
        }
        XCTAssertEqual(lenses.count, 1)
        let lens = try XCTUnwrap(lenses.first)
        let rect = lens.convert(lens.bounds, to: dock)
        let offset = (CGFloat(index) - CGFloat(count - 1) / 2) * CGFloat(pitch)
        XCTAssertEqual(rect.width, 66, accuracy: 0.5)
        XCTAssertEqual(rect.height, 41, accuracy: 0.5)
        XCTAssertEqual(rect.midX, dock.bounds.midX + offset, accuracy: 0.5)
        XCTAssertEqual(rect.midY, dock.bounds.midY, accuracy: 0.5)
      }
    }
  }

  @MainActor
  func testGlassDockRetainsLensAndNeverEchoesAnExternalSelection() throws {
    let dock = GlassDock(frame: CGRect(x: 0, y: 0, width: 243, height: 54))
    let initial = ["home", "asta", "more"]
    func apply(_ index: Int, _ tabs: [String]) {
      dock.apply(["control": ["items": tabs.map { ["id": $0, "label": $0,
        "icon": $0 == "home" ? "mobile-home" : $0 == "more" ? "layout-grid" : $0] },
        "index": index, "scope": "main"]])
      dock.layoutIfNeeded()
    }
    var commands = [String]()
    dock.send = { commands.append($0 + ":" + $1) }
    apply(0, initial)
    let lens = dock.lens
    if #available(iOS 26.0, *) { XCTAssertTrue(lens.effect is UIGlassEffect) }
    XCTAssertEqual(dock.subviews.compactMap { $0 as? UIVisualEffectView }.count, 1)
    XCTAssertFalse(dock.subviews.contains { $0 is UISegmentedControl })
    XCTAssertLessThan(lens.bounds.width, dock.bounds.width / 3)
    XCTAssertEqual(lens.contentView.layer.cornerRadius, 20)
    XCTAssertEqual(lens.contentView.backgroundColor?.cgColor.alpha, 0)
    let glassIndex = try XCTUnwrap(dock.subviews.firstIndex(of: lens))
    for button in dock.buttons {
      XCTAssertGreaterThan(try XCTUnwrap(dock.subviews.firstIndex(of: button)), glassIndex)
      XCTAssertTrue(button.glyph.image === button.source)
    }
    if !UIAccessibility.isReduceMotionEnabled {
      let active = dock.buttons[0]
      active.isHighlighted = true
      active.layoutIfNeeded()
      active.isHighlighted = false
      XCTAssertNil(active.currentImage)
      XCTAssertNotNil(active.glyph.image)
      XCTAssertTrue(active.glyph.image === active.source)
      XCTAssertTrue(dock.buttons[1].glyph.image === dock.buttons[1].source)
      XCTAssertFalse(active.glyph.isUserInteractionEnabled)
    }
    XCTAssertTrue(dock.hitTest(lens.center, with: nil) === dock.buttons[0])
    dock.frame.size.height = 0
    dock.layoutIfNeeded()
    dock.frame.size.height = 54
    dock.layoutIfNeeded()
    XCTAssertEqual(lens.bounds.size, CGSize(width: 62, height: 40))
    XCTAssertFalse(lens.isHidden)
    XCTAssertEqual(lens.center, dock.buttons[0].center)
    XCTAssertEqual(dock.buttons.count, 3)
    XCTAssertTrue(dock.buttons.allSatisfy { $0.regular != nil && $0.glyph.image != nil })
    XCTAssertTrue(dock.buttons[0].isSelected)
    let first = dock.buttons[0]
    dock.buttons[2].sendActions(for: .touchUpInside)
    XCTAssertTrue(dock.buttons[2].isSelected)
    XCTAssertEqual(lens.center, dock.buttons[2].center)
    apply(1, initial)
    XCTAssertTrue(dock.lens === lens && dock.buttons[0] === first)
    XCTAssertTrue(dock.buttons[1].isSelected)
    apply(2, ["home", "asta", "agent", "more"])
    XCTAssertEqual(dock.buttons.count, 4)
    XCTAssertTrue(dock.buttons[2].isSelected)
    XCTAssertEqual(commands, ["main:more"])
  }

  @MainActor
  func testLensOnlyMovesCoveredPixelsInEachGlyph() throws {
    XCTAssertEqual(DockMask.magnification(x: -31, y: 0, radius: 20, straight: 11), 0)
    XCTAssertGreaterThan(DockMask.magnification(x: 17, y: 5, radius: 20, straight: 11), 0.1)
    for name in ["mobile-home", "mobile-home-fill", "asta", "terminal", "layout-grid"] {
      let mask = try XCTUnwrap(DockMask(try XCTUnwrap(NativeGlyph.image(name, size: 22))))
      func alpha(_ x: CGFloat) throws -> [UInt8] {
        let rect = CGRect(x: x, y: -20, width: 62, height: 40)
        let image = try XCTUnwrap(mask.image(center: .zero, lens: rect)?.cgImage)
        let data = try XCTUnwrap(image.dataProvider?.data)
        let p = try XCTUnwrap(CFDataGetBytePtr(data))
        return (0..<(image.width * image.height)).map { p[4 * $0 + 3] }
      }
      let identity = try alpha(60), partial = try alpha(0), centered = try alpha(-31)
      let width = Int(Double(identity.count).squareRoot())
      let left = identity.indices.filter { $0 % width < width / 2 }
      let right = identity.indices.filter { $0 % width > width / 2 }
      XCTAssertTrue(left.allSatisfy { identity[$0] == partial[$0] }, name)
      XCTAssertTrue(right.contains { identity[$0] != partial[$0] }, name)
      XCTAssertTrue(centered == identity, "Resting glyph changed for \(name)")
    }
  }

  @MainActor
  func testEffortLensTracksSavedValueWithoutSendingDuplicateChanges() {
    let view = EffortControl(frame: CGRect(x: 0, y: 0, width: 342, height: 52))
    var changes = [String]()
    view.send = { changes.append($0 + ":" + $1) }
    var state: [String: Any] = [
      "labels": ["None", "Low", "High"], "index": -1, "enabled": true,
    ]
    view.apply(["control": state])
    view.layoutIfNeeded()
    XCTAssertTrue(view.segments.superview === view)
    XCTAssertEqual(view.segments.numberOfSegments, 3)
    XCTAssertEqual(view.segments.selectedSegmentIndex, UISegmentedControl.noSegment)
    XCTAssertEqual(view.segments.bounds.height, 44)
    view.segments.selectedSegmentIndex = 2
    view.segments.sendActions(for: .valueChanged)
    state["pulling"] = true
    view.apply(["control": state])
    XCTAssertEqual(view.segments.selectedSegmentIndex, UISegmentedControl.noSegment)
    state["pulling"] = false
    state["enabled"] = false
    state["index"] = 1
    view.apply(["control": state])
    XCTAssertFalse(view.segments.isEnabled)
    XCTAssertEqual(view.segments.selectedSegmentIndex, 1)
    XCTAssertTrue(changes.isEmpty)
  }

  @MainActor
  func testSettingsSwitchRevertsAndRespectsDisabledUpdates() {
    let view = NativeSwitch(frame: .zero)
    let state: [String: Any] = ["scope": "fast", "enabled": true, "value": false]
    view.apply(["control": state])
    var calls = [String]()
    view.send = { calls.append($0 + ":" + $1) }
    view.toggle.isOn = true
    view.toggle.sendActions(for: .valueChanged)
    view.apply(["control": state])
    XCTAssertFalse(view.toggle.isOn)
    var disabled = state
    disabled["enabled"] = false
    disabled["value"] = true
    view.apply(["control": disabled])
    XCTAssertFalse(view.toggle.isEnabled)
    XCTAssertTrue(view.toggle.isOn)
    XCTAssertEqual(calls, ["fast:on"])
  }

  @MainActor
  func testSidebarUsesNativeBlurWithoutAnIdleAnimator() throws {
    let surface = MaterialSurface(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    for value in [0.0, 0.4, 0.95, 1.0, 0.65, 0.2, 0.0] {
      surface.apply(["kind": "history", "strength": value])
      if value == 1 || value == 0 {
        XCTAssertNil(surface.animator)
        if value == 0 { XCTAssertNil(surface.effectView.effect) }
        else if !UIAccessibility.isReduceTransparencyEnabled && !UIAccessibility.isDarkerSystemColorsEnabled {
          XCTAssertTrue(surface.effectView.effect is UIBlurEffect)
        }
      } else if !UIAccessibility.isReduceTransparencyEnabled && !UIAccessibility.isDarkerSystemColorsEnabled {
        XCTAssertEqual(try XCTUnwrap(surface.animator).fractionComplete, value, accuracy: 0.002)
      }
    }
  }

  @MainActor
  func testReturningFromSettingsRebindsTheBackdropWithoutRecreatingTheSurface() throws {
    guard !UIAccessibility.isReduceTransparencyEnabled, !UIAccessibility.isDarkerSystemColorsEnabled else { return }
    for kind in ["top", "history"] {
      let surface = MaterialSurface(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
      surface.apply(["kind": kind, "strength": 1])
      surface.layoutIfNeeded()
      let layer = surface.effectView
      let old = try XCTUnwrap(layer.effect)
      let mask = layer.mask
      surface.apply(["kind": kind, "strength": 1, "restoreBackdrop": true])
      if kind == "top" {
        XCTAssertNotNil(mask)
        XCTAssertTrue(mask === layer.mask)
        surface.layoutIfNeeded()
        XCTAssertTrue(mask === layer.mask)
      }
      XCTAssertTrue(layer === surface.effectView)
      XCTAssertTrue(layer.effect is UIBlurEffect)
      XCTAssertFalse(old === layer.effect)
      XCTAssertNil(surface.animator)
    }
  }

  @MainActor
  func testToolbarTouchesCommandsAndAppearanceChanges() async throws {
    let surface = MaterialSurface(frame: CGRect(x: 0, y: 0, width: 402, height: 126))
    // Isolate the menu from the Flutter host's own presentations and dismissals.
    let previousWindow = try XCTUnwrap(UIApplication.shared.windows.first(where: { $0.isKeyWindow }))
    let scene = try XCTUnwrap(previousWindow.windowScene)
    let window = UIWindow(windowScene: scene)
    let host = UIViewController()
    window.rootViewController = host
    window.makeKeyAndVisible()
    defer {
      window.isHidden = true
      previousWindow.makeKey()
    }
    host.view.addSubview(surface)
    let controls: [String: Any] = [
      "scope": "test/first", "display": "聊天", "title": "对话",
      "actions": [["title": "复制", "icon": "copy", "id": "copy"],
                  ["title": "设置", "icon": "settings", "id": "settings"],
                  ["title": "模型", "icon": "sliders", "id": "model"]],
      "lanes": [["title": "Agent", "icon": "terminal", "id": "agent", "checked": true]]
    ]
    var received: [String] = []
    surface.send = { received.append($0 + ":" + $1) }
    surface.apply(["kind": "top", "dark": false, "toolbar": controls])
    surface.layoutIfNeeded()
    let bar = try XCTUnwrap(surface.toolbar)
    XCTAssertTrue(surface.isUserInteractionEnabled)
    XCTAssertFalse(surface.accessibilityElementsHidden)
    XCTAssertNil(surface.animator)
    XCTAssertNotNil(bar.sidebar.image(for: .normal))
    bar.sidebar.sendActions(for: .touchUpInside)
    XCTAssertEqual(received, ["test/first:sidebar"])
    if #available(iOS 14.0, *) {
      XCTAssertTrue(bar.options.showsMenuAsPrimaryAction)
      XCTAssertTrue(bar.mode.showsMenuAsPrimaryAction)
      let option = try XCTUnwrap(bar.options.menu?.children.first as? UIAction)
      XCTAssertEqual(option.identifier.rawValue, "copy")
      XCTAssertNotNil(option.image)
      XCTAssertEqual((bar.mode.menu?.children.first as? UIAction)?.state, .on)
      if #available(iOS 16.0, *) {
        let model = try XCTUnwrap(bar.options.menu?.children.last as? UIAction)
        XCTAssertEqual(model.identifier.rawValue, "model")
        XCTAssertTrue(model.attributes.contains(.keepsMenuPresented))
        let settings = try XCTUnwrap(bar.options.menu?.children[1] as? UIAction)
        XCTAssertEqual(settings.identifier.rawValue, "settings")
        XCTAssertTrue(settings.attributes.contains(.keepsMenuPresented))
        XCTAssertFalse(option.attributes.contains(.keepsMenuPresented))
        XCTAssertFalse(try XCTUnwrap(bar.mode.menu?.children.first as? UIAction).attributes.contains(.keepsMenuPresented))
      }
    }
    if #available(iOS 26.0, *) { XCTAssertNotNil(bar.sidebar.configuration) }
    guard #available(iOS 14.0, *) else { return }
    let buttons = [bar.options, bar.mode]
    for dark in [true, false, true] {
      let original = try buttons.map { try XCTUnwrap($0.menu) }
      let style: UIUserInterfaceStyle = dark ? .dark : .light
      var config: [String: Any] = ["kind": "top", "dark": dark, "toolbar": controls]
      if dark { config["tint"] = 0xf018181a }
      surface.apply(config)
      surface.layoutIfNeeded()
      XCTAssertTrue(bar === surface.toolbar)
      XCTAssertEqual(surface.overrideUserInterfaceStyle, style)
      XCTAssertNil(surface.animator)
      for (button, previous) in zip(buttons, original) {
        XCTAssertEqual(button.overrideUserInterfaceStyle, style)
        XCTAssertFalse(previous === button.menu)
        XCTAssertEqual(button.menu?.children.count, previous.children.count)
      }
      let updated = try buttons.map { try XCTUnwrap($0.menu) }
      let layer = surface.effectView
      let mask = try XCTUnwrap(layer.mask?.layer as? CAGradientLayer)
      let alpha = try XCTUnwrap(mask.colors as? [CGColor]).map { $0.alpha }
      XCTAssertEqual(alpha[3], dark ? 0.35 : 0.97, accuracy: 0.005)
      config["restoreBackdrop"] = true
      surface.apply(config)
      surface.layoutIfNeeded()
      XCTAssertTrue(mask === layer.mask?.layer)
      if !UIAccessibility.isReduceTransparencyEnabled && !UIAccessibility.isDarkerSystemColorsEnabled {
        let opacity = try XCTUnwrap(layer.contentView.backgroundColor?.cgColor.alpha)
        XCTAssertEqual(opacity, dark ? 240.0 / 255 : 0, accuracy: 0.005)
      }
      for (button, current) in zip(buttons, updated) { XCTAssertTrue(current === button.menu) }
      // Verify the first actual presentation, not just the source button's traits.
      if #available(iOS 17.4, *) {
        func copyLabel() -> UILabel? {
          var views: [UIView] = scene.windows.filter { !$0.isHidden }
          while let view = views.popLast() {
            if let label = view as? UILabel, label.text == "复制" { return label }
            views.append(contentsOf: view.subviews)
          }
          return nil
        }
        bar.options.performPrimaryAction()
        for _ in 0..<100 {
          if copyLabel() != nil { break }
          try await Task.sleep(nanoseconds: 20_000_000)
        }
        let label = try XCTUnwrap(copyLabel(), "Missing first menu after changing to \(style.rawValue)")
        XCTAssertEqual(label.traitCollection.userInterfaceStyle, style)
        bar.options.contextMenuInteraction?.dismissMenu()
        for _ in 0..<100 {
          if NativeMenuButton.canPresent(in: window) && copyLabel() == nil { break }
          try await Task.sleep(nanoseconds: 20_000_000)
        }
        XCTAssertTrue(NativeMenuButton.canPresent(in: window))
        XCTAssertNil(copyLabel())
      }
    }
  }

  @MainActor
  func testComposerGlassIsConfinedToItsRoundedField() throws {
    let surface = MaterialSurface(frame: CGRect(x: 22, y: 0, width: 358, height: 44))
    surface.apply(["kind": "glass", "radius": 22])
    surface.layoutIfNeeded()
    let effect = surface.effectView
    XCTAssertEqual(effect.frame, surface.bounds)
    XCTAssertNil(effect.mask)
    surface.frame.size.height = 88
    surface.layoutIfNeeded()
    XCTAssertTrue(effect === surface.effectView)
    XCTAssertEqual(effect.frame, CGRect(x: 0, y: 0, width: 358, height: 88))
    XCTAssertEqual(surface.subviews.compactMap { $0 as? UIVisualEffectView }.count, 1)
    XCTAssertNil(surface.animator)
  }

  @MainActor
  func testInteractivePresentationAndDismissal() async throws {
    guard #available(iOS 17.4, *) else { throw XCTSkip("Native action sheets on older iOS") }
    let host = try XCTUnwrap(UIApplication.shared.windows.first(where: { $0.isKeyWindow })?.rootViewController?.view)
    let item = try XCTUnwrap(NativeCommand(["title": "Copy", "icon": "copy", "id": "copy"]))
    let anchor = MenuAnchor(type: .custom)
    let source = CGRect(x: 32, y: 300, width: 44, height: 44)
    var saved = [String?]()
    let ended = expectation(description: "UIKit completed dismissal")
    anchor.present(in: host, source: source, dark: false, title: "", commands: [item]) {
      saved.append($0)
      ended.fulfill()
    }
    try await Task.sleep(nanoseconds: 600_000_000)
    XCTAssertTrue(anchor.presented)
    XCTAssertTrue(anchor.isHeld)
    XCTAssertEqual(anchor.frame, source)
    XCTAssertTrue(saved.isEmpty)
    // A Flutter touch sent by a previous presentation must not close this one.
    NativeMenuButton.dismiss(in: try XCTUnwrap(host.window), outside: UUID().uuidString)
    try await Task.sleep(nanoseconds: 1_500_000_000)
    XCTAssertTrue(anchor.isHeld)
    XCTAssertTrue(saved.isEmpty)
    anchor.contextMenuInteraction?.dismissMenu()
    await fulfillment(of: [ended], timeout: 4)
    XCTAssertNil(anchor.superview)
    XCTAssertEqual(saved.count, 1)
    XCTAssertNil(saved.first ?? nil)
  }
}
