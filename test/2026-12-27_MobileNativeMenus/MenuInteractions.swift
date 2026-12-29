import XCTest

final class MenuInteractions: XCTestCase {
  private let app = XCUIApplication(bundleIdentifier: "com.cyjai.astrion.astrionMobile")

  private func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
    app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
  }

  private func shot(_ title: String) {
    let screenshot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    screenshot.name = title
    screenshot.lifetime = .keepAlways
    add(screenshot)
  }

  private func item(_ title: String) -> XCUIElement {
    app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", title)).firstMatch
  }

  func testControlMenus() throws {
    continueAfterFailure = false
    app.launch()
    let width = app.frame.width, height = app.frame.height
    let toolbar = app.buttons["astrion.options"]
    XCTAssertTrue(toolbar.waitForExistence(timeout: 8))
    shot("top")
    toolbar.tap()
    XCTAssertTrue(item("在聊天中查找").waitForExistence(timeout: 4))
    shot("options")
    point(30, 165).tap()
    point(44, height - 94).tap()
    XCTAssertTrue(item("相机").waitForExistence(timeout: 4))
    shot("plus")
    point(width - 32, 230).tap()
    // In a hybrid view hierarchy XCUITest can report isHittable=false for
    // visible Flutter semantics. Use the row's bounds and test the actual tap.
    let reply = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "消息操作"))
      .allElementsBoundByIndex.last { $0.frame.midY > 120 && $0.frame.midY < height - 116 }
    let target = try XCTUnwrap(reply)
    point(target.frame.midX, target.frame.midY).tap()
    XCTAssertTrue(item("选择文本").waitForExistence(timeout: 4))
    shot("reply")
    item("复制").tap()
    XCTAssertTrue(item("已复制").waitForExistence(timeout: 3))
    app.buttons["astrion.sidebar"].tap()
    let row = item("查询任务运行时间")
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    shot("sidebar")
    row.press(forDuration: 0.78)
    XCTAssertTrue(item("复制标题").waitForExistence(timeout: 4))
    shot("title")
    item("复制标题").tap()
    point(width - 10, height * 0.6).tap()
    app.buttons["astrion.modes"].tap()
    XCTAssertTrue(item("工作区").waitForExistence(timeout: 4))
    shot("mode")
    point(24, height - 180).tap()
    point(width / 2, height - 260).press(forDuration: 0.82)
    XCTAssertTrue(item("选择文本").waitForExistence(timeout: 4))
    shot("message")
    point(32, 160).tap()
    point(width / 2, height - 94).tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 3))
    shot("typing")
    point(width - 36, 235).tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 4))
    let home = app.buttons["astrion.tab.home"]
    XCTAssertTrue(home.waitForExistence(timeout: 4))
    XCTAssertTrue(home.isSelected)
    shot("after-keyboard")
    toolbar.tap()
    item("在聊天中查找").tap()
    XCTAssertTrue(app.searchFields.firstMatch.waitForExistence(timeout: 3) || item("搜索").exists)
    shot("action")
  }

  func testConversationControlsAndContextMenu() {
    continueAfterFailure = false
    app.terminate()
    app.launch()
    let toolbar = app.buttons["astrion.options"]
    XCTAssertTrue(toolbar.waitForExistence(timeout: 9))
    toolbar.tap()
    XCTAssertTrue(item("上下文").waitForExistence(timeout: 4))
    XCTAssertFalse(item("权限与执行环境").exists)
    item("上下文").tap()
    let threshold = app.descendants(matching: .any).matching(
      NSPredicate(format: "label CONTAINS %@", "深度压缩阈值")).firstMatch
    XCTAssertTrue(threshold.waitForExistence(timeout: 4))
    point(35, 130).tap()
    XCTAssertTrue(threshold.waitForNonExistence(timeout: 3))
    app.buttons["astrion.modes"].tap()
    item("Agent").tap()
    toolbar.tap()
    XCTAssertTrue(item("权限与执行环境").waitForExistence(timeout: 4))
    item("权限与执行环境").tap()
    for label in ["运行模式", "网络权限", "执行环境"] {
      let row = app.descendants(matching: .any).matching(
        NSPredicate(format: "label BEGINSWITH %@", label)).firstMatch
      XCTAssertTrue(row.waitForExistence(timeout: 4))
    }
  }

  func testSidebarCollapseClearsLongPressMenu() {
    continueAfterFailure = false
    app.launch()
    let sidebar = app.buttons["astrion.sidebar"]
    XCTAssertTrue(sidebar.waitForExistence(timeout: 8))
    sidebar.tap()
    let row = item("查询任务运行时间")
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    row.press(forDuration: 0.78)
    XCTAssertTrue(item("复制标题").waitForExistence(timeout: 4))
    let outside = point(app.frame.width - 9, app.frame.height * 0.65)
    outside.tap()
    XCTAssertTrue(item("复制标题").waitForNonExistence(timeout: 3))
    // On some system versions the native menu consumes the outside tap.
    if !row.waitForNonExistence(timeout: 1) { outside.tap() }
    XCTAssertTrue(row.waitForNonExistence(timeout: 3))
    sidebar.tap()
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    XCTAssertFalse(item("复制标题").exists)
  }

  func testReturnFromSettingsPreservesExpandedSidebar() {
    continueAfterFailure = false
    app.terminate()
    app.launch()
    let sidebar = app.buttons["astrion.sidebar"]
    XCTAssertTrue(sidebar.waitForExistence(timeout: 9))
    sidebar.tap()
    let row = item("查询任务运行时间")
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    item("设置").tap()
    let appearance = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "外观")).firstMatch
    XCTAssertTrue(appearance.waitForExistence(timeout: 5))
    item("关闭").tap()
    XCTAssertTrue(appearance.waitForNonExistence(timeout: 4))
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    point(app.frame.width - 9, app.frame.height * 0.65).tap()
    XCTAssertTrue(row.waitForNonExistence(timeout: 3))
    XCTAssertTrue(sidebar.waitForExistence(timeout: 3))
  }

  func testSettingsMenus() {
    continueAfterFailure = false
    app.terminate()
    app.launch()
    let toolbar = app.buttons["astrion.options"]
    XCTAssertTrue(toolbar.waitForExistence(timeout: 9))
    toolbar.tap()
    item("设置").tap()
    let appearance = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "外观")).firstMatch
    XCTAssertTrue(appearance.waitForExistence(timeout: 5))
    appearance.tap()
    XCTAssertTrue(item("深色").waitForExistence(timeout: 4))
    shot("appearance")
    point(24, 150).tap()
    app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "语言")).firstMatch.tap()
    XCTAssertTrue(item("English").waitForExistence(timeout: 4))
    shot("language")
    point(24, 150).tap()
  }
}
