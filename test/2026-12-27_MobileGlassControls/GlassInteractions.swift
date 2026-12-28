import XCTest

final class GlassInteractions: XCTestCase {
  private let app = XCUIApplication(bundleIdentifier: "com.cyjai.astrion.astrionMobile")

  private func shot(_ name: String) {
    let frame = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    frame.name = name
    frame.lifetime = .keepAlways
    add(frame)
  }

  private func start() {
    continueAfterFailure = false
    app.launch()
    XCTAssertTrue(app.buttons["astrion.attach"].waitForExistence(timeout: 8))
  }

  private func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
    app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
  }

  private func item(_ label: String) -> XCUIElement {
    app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
  }

  private func assertDockCenters(pinned: Bool = false) {
    let ids = pinned ? ["home", "asta", "agent", "more"] : ["home", "asta", "more"]
    let count = CGFloat(ids.count)
    let pitch = min(81, ((app.frame.width - 64) / count).rounded(.down))
    for (index, id) in ids.enumerated() {
      let button = app.buttons["astrion.tab." + id]
      XCTAssertTrue(button.waitForExistence(timeout: 4))
      let offset = (CGFloat(index) - (count - 1) / 2) * pitch
      XCTAssertEqual(button.frame.midX, app.frame.midX + offset, accuracy: 1, id)
      // The dedicated 402×874 iPhone simulator has a Home indicator.
      if app.frame.size == CGSize(width: 402, height: 874) {
        XCTAssertEqual(app.frame.maxY - button.frame.midY, 47.5, accuracy: 1, id)
      }
    }
  }

  func testDockCentersAfterSettings() {
    start()
    assertDockCenters()
    app.buttons["astrion.options"].tap()
    item("设置").tap()
    XCTAssertTrue(app.switches["astrion.switch.在底部固定 Agent"].waitForExistence(timeout: 5))
    item("关闭").tap()
    XCTAssertTrue(app.buttons["astrion.attach"].waitForExistence(timeout: 4))
    assertDockCenters()
  }

  func testDockAndAttachment() {
    start()
    let plus = app.buttons["astrion.attach"]
    let home = app.buttons["astrion.tab.home"]
    let asta = app.buttons["astrion.tab.asta"]
    let more = app.buttons["astrion.tab.more"]
    XCTAssertTrue(home.waitForExistence(timeout: 4))
    XCTAssertTrue(home.isSelected)
    let anchor = plus.frame
    shot("home")
    plus.tap()
    XCTAssertTrue(item("相机").waitForExistence(timeout: 3))
    shot("attach")
    point(app.frame.width - 40, 215).tap()
    XCTAssertTrue(plus.waitForExistence(timeout: 3))
    XCTAssertEqual(anchor, plus.frame)
    asta.tap()
    XCTAssertTrue(asta.isSelected)
    shot("asta")
    more.tap()
    XCTAssertTrue(more.isSelected)
    shot("more")
    more.press(forDuration: 0.18, thenDragTo: home)
    XCTAssertTrue(home.isSelected)
    shot("returned")
  }

  func testComposerTapClosesAttachmentMenu() {
    start()
    let plus = app.buttons["astrion.attach"]
    let field = app.textFields.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 4))
    let center = CGPoint(x: field.frame.midX, y: field.frame.midY)
    plus.tap()
    XCTAssertTrue(item("相机").waitForExistence(timeout: 3))
    point(center.x, center.y).tap()
    XCTAssertTrue(item("相机").waitForNonExistence(timeout: 3))
    XCTAssertTrue(plus.exists)
  }

  func testRepeatedNativeMenusLeaveFlutterUsable() {
    start()
    let plus = app.buttons["astrion.attach"]
    let toolbar = app.buttons["astrion.options"]
    let modes = app.buttons["astrion.modes"]
    let w = app.frame.width, h = app.frame.height
    for i in 0..<8 {
      let button = i < 5 ? plus : (i == 6 ? modes : toolbar)
      let caption = i < 5 ? "相机" : (i == 6 ? "工作区" : "模型与推理")
      button.tap()
      XCTAssertTrue(item(caption).waitForExistence(timeout: 3), "menu \(i)")
      point(w - 9, i < 5 ? h * 0.36 : h * 0.80).tap()
      XCTAssertTrue(item(caption).waitForNonExistence(timeout: 3), "dismiss \(i)")
    }
    verifyFlutterInput()
  }

  func testRapidAttachmentMenuTaps() throws {
    start()
    let plus = app.buttons["astrion.attach"]
    let anchor = point(plus.frame.midX, plus.frame.midY)
    for i in 0..<5 {
      anchor.tap()
      XCTAssertTrue(item("相机").waitForExistence(timeout: 3), "open \(i)")
      // The visible Files row covers the old '+' position. Deliver the second
      // touch to the Flutter surface while UIKit is dismissing the menu.
      point(app.frame.width - 12, 210).doubleTap()
      XCTAssertTrue(item("相机").waitForNonExistence(timeout: 3), "close \(i)")
      XCTAssertFalse(app.tabBars["DOC.browsingModeTabBar"].exists)
    }
    let height = app.frame.height
    let reply = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "消息操作"))
      .allElementsBoundByIndex.last { $0.frame.midY > 120 && $0.frame.midY < height - 116 }
    let target = try XCTUnwrap(reply)
    point(target.frame.midX, target.frame.midY).tap()
    XCTAssertTrue(item("选择文本").waitForExistence(timeout: 4))
    item("复制").tap()
    XCTAssertTrue(item("已复制").waitForExistence(timeout: 3))
    verifyFlutterInput()
  }

  private func verifyFlutterInput() {
    // A UIKit button can still work when Flutter has lost the touch sequence.
    let field = app.textFields.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 3))
    point(field.frame.midX, field.frame.midY).tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 4))
    field.typeText("menu-check")
    XCTAssertTrue(item("发送").waitForExistence(timeout: 3))
  }

  func testRepeatedPressesOnMenuOrigin() {
    start()
    let plus = app.buttons["astrion.attach"]
    for _ in 0..<3 {
      plus.tap(withNumberOfTaps: 8, numberOfTouches: 1)
      if item("相机").exists { point(app.frame.width - 12, 210).tap() }
      let files = app.tabBars["DOC.browsingModeTabBar"]
      if files.waitForExistence(timeout: 2) {
        app.buttons.matching(NSPredicate(format: "label IN %@", ["取消", "Cancel", "Close", "关闭"])).firstMatch.tap()
        XCTAssertTrue(files.waitForNonExistence(timeout: 4))
      }
      XCTAssertTrue(plus.waitForExistence(timeout: 3))
    }
    verifyFlutterInput()
  }

  func testFilesAndCancel() {
    start()
    let plus = app.buttons["astrion.attach"]
    plus.tap()
    item("文件").tap()
    let cancel = app.buttons.matching(NSPredicate(format: "label IN %@", ["取消", "Cancel", "Close", "关闭"])).firstMatch
    XCTAssertTrue(cancel.waitForExistence(timeout: 6))
    cancel.tap()
    XCTAssertTrue(plus.waitForExistence(timeout: 4))
    plus.tap()
    XCTAssertTrue(item("相机").waitForExistence(timeout: 4))
    point(300, 225).tap()
  }

  func testToolbarSheetTransitions() {
    start()
    let options = app.buttons["astrion.options"]
    for label in ["上下文", "模型与推理", "上下文", "模型与推理"] {
      options.tap()
      let action = item(label)
      XCTAssertTrue(action.waitForExistence(timeout: 4))
      action.tap()
      let marker = label == "上下文" ? app.descendants(matching: .any).matching(
        NSPredicate(format: "label CONTAINS %@", "深度压缩阈值")).firstMatch : app.descendants(matching: .any)["astrion.effort"]
      XCTAssertTrue(marker.waitForExistence(timeout: 4))
      point(26, 115).tap()
      XCTAssertTrue(marker.waitForNonExistence(timeout: 4))
    }
  }

  func testComposerModelAfterToolbarDismissal() {
    start()
    let rail = app.descendants(matching: .any)["astrion.effort"]
    app.buttons["astrion.options"].tap()
    let menuChoice = item("模型与推理")
    XCTAssertTrue(menuChoice.waitForExistence(timeout: 4))
    point(app.frame.width - 10, app.frame.height * 0.85).tap()
    XCTAssertTrue(menuChoice.waitForNonExistence(timeout: 4))
    XCTAssertFalse(rail.exists)

    let field = app.textFields.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 4))
    point(field.frame.midX, field.frame.midY).tap()
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(keyboard.waitForExistence(timeout: 4))
    let model = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "6.3 Astra")).firstMatch
    XCTAssertTrue(model.waitForExistence(timeout: 4))
    point(model.frame.midX, model.frame.midY).tap()
    XCTAssertTrue(rail.waitForExistence(timeout: 4))
    XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))
    point(26, 115).tap()
    XCTAssertTrue(rail.waitForNonExistence(timeout: 4))
  }

  func testModelControls() {
    start()
    app.buttons["astrion.modes"].tap()
    item("Agent").tap()
    app.buttons["astrion.options"].tap()
    item("模型与推理").tap()
    let controls = app.descendants(matching: .any)
    let rail = controls["astrion.effort"]
    let swarm = app.switches["astrion.switch.swarm"]
    let automatic = app.switches["astrion.switch.default-reasoning"]
    let fast = app.switches["astrion.switch.chatgpt-fast"]
    XCTAssertTrue(rail.waitForExistence(timeout: 5))
    for toggle in [swarm, automatic, fast] {
      XCTAssertTrue(toggle.waitForExistence(timeout: 5))
    }
    shot("model")
    // A single adjustable Flutter semantics node describes the UIKit rail.
    // Crossing a stop must not produce a second model write.
    let low = rail.coordinate(withNormalizedOffset: CGVector(dx: 1.5 / 6, dy: 0.5))
    let high = rail.coordinate(withNormalizedOffset: CGVector(dx: 3.5 / 6, dy: 0.5))
    low.tap()
    XCTAssertEqual(rail.value as? String, "低")
    low.press(forDuration: 0.15, thenDragTo: high)
    XCTAssertEqual(rail.value as? String, "高")
    shot("effort")
    automatic.tap()
    XCTAssertEqual(automatic.value as? String, "1")
    XCTAssertEqual(rail.value as? String, "默认")
    fast.tap()
    XCTAssertEqual(fast.value as? String, "1")
    shot("auto-fast")
    let center = point(rail.frame.midX, rail.frame.midY)
    center.press(forDuration: 0.16, thenDragTo: center.withOffset(CGVector(dx: 2, dy: 72)))
    XCTAssertTrue(swarm.waitForExistence(timeout: 4))
    XCTAssertEqual(swarm.value as? String, "1")
    XCTAssertEqual(automatic.value as? String, "1")
    shot("swarm")
    swarm.tap()
    XCTAssertEqual(swarm.value as? String, "0")
  }

  func testSettingsFromToolbarAndSidebar() {
    start()
    let pin = app.switches["astrion.switch.在底部固定 Agent"]
    let close = item("关闭")
    for viaMenu in [true, false, true] {
      let origin = viaMenu ? "astrion.options" : "astrion.sidebar"
      XCTAssertTrue(app.buttons[origin].waitForExistence(timeout: 5))
      app.buttons[origin].tap()
      let settings = item("设置")
      XCTAssertTrue(settings.waitForExistence(timeout: 5))
      settings.tap()
      XCTAssertTrue(pin.waitForExistence(timeout: 6))
      XCTAssertTrue(close.waitForExistence(timeout: 3))
      XCTAssertTrue(pin.isHittable)
      if viaMenu {
        let original = pin.value as? String
        pin.tap()
        XCTAssertNotEqual(pin.value as? String, original)
        pin.tap()
        XCTAssertEqual(pin.value as? String, original)
      } else {
        let y = pin.frame.midY
        let start = pin.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        start.press(forDuration: 0.08, thenDragTo: start.withOffset(CGVector(dx: 0, dy: -125)))
        XCTAssertLessThan(pin.frame.midY, y - 35)
      }
      close.tap()
      XCTAssertTrue(pin.waitForNonExistence(timeout: 5))
      if !viaMenu { point(app.frame.width - 9, app.frame.height * 0.65).tap() }
    }
  }

  func testPhoneSwitches() {
    start()
    app.buttons["astrion.options"].tap()
    item("设置").tap()
    let pin = app.switches["astrion.switch.在底部固定 Agent"]
    XCTAssertTrue(pin.waitForExistence(timeout: 5))
    XCTAssertGreaterThanOrEqual(app.switches.count, 5)
    pin.tap()
    XCTAssertEqual(pin.value as? String, "1")
    shot("preferences")
    item("关闭").tap()
    let agent = app.buttons["astrion.tab.agent"]
    XCTAssertTrue(agent.waitForExistence(timeout: 4))
    assertDockCenters(pinned: true)
    shot("dock-four")
    agent.press(forDuration: 0.78)
    XCTAssertTrue(item("取消固定").waitForExistence(timeout: 4))
    item("取消固定").tap()
    XCTAssertTrue(agent.waitForNonExistence(timeout: 4))
    assertDockCenters()
  }

  func testNestedSteps() throws {
    start()
    let rows = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "48"))
    try XCTUnwrap(rows.allElementsBoundByIndex.last(where: { $0.isHittable })).tap()
    shot("work")
    let group = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "读取")).firstMatch
    XCTAssertTrue(group.waitForExistence(timeout: 4))
    group.tap()
    shot("steps")
    let leaf = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "读取行程安排")).firstMatch
    XCTAssertTrue(leaf.waitForExistence(timeout: 3))
    leaf.tap()
    shot("output")
  }
}
