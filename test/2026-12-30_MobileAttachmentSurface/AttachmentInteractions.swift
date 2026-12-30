import XCTest

final class AttachmentInteractions: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "com.cyjai.astrion.mobile.attachmentPreview56")

  private func item(_ label: String) -> XCUIElement {
    app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
  }
  private func id(_ value: String) -> XCUIElement {
    app.descendants(matching: .any).matching(identifier: value).firstMatch
  }
  private func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
    app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
  }
  private func save(_ name: String) {
    let shot = XCTAttachment(screenshot: app.screenshot())
    shot.name = name
    shot.lifetime = .keepAlways
    add(shot)
  }
  override func setUpWithError() throws {
    continueAfterFailure = false
    app.launchArguments = ["-AstrionPreviewPhotos"]
    app.launch()
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
  }

  private func open() {
    let plus = id("astrion.attach")
    if plus.waitForExistence(timeout: 3) {
      point(plus.frame.midX, plus.frame.midY).tap()
    } else {
      point(44, app.frame.height - 104).tap()
    }
    XCTAssertTrue(id("attachment-photos").waitForExistence(timeout: 5), app.debugDescription)
    XCTAssertTrue(id("attachment-files").exists)
  }
  private func gallery() {
    id("attachment-photos").tap()
    XCTAssertTrue(id("recent-photos").waitForExistence(timeout: 5))
    XCTAssertTrue(item("照片 1").waitForExistence(timeout: 3), app.debugDescription)
  }
  func testExpansionAndReturn() {
    let center = point(app.frame.width / 2, app.frame.height / 3)
    center.press(forDuration: 0.08, thenDragTo: point(app.frame.width / 2, app.frame.height * 0.71))
    open()
    save("scrolled-menu")
    for i in 0..<4 {
      gallery()
      if i == 0 { save("photo-grid") }
      item("返回").tap()
      XCTAssertTrue(id("attachment-photos").waitForExistence(timeout: 3))
    }
    point(app.frame.width - 20, 220).tap()
    XCTAssertTrue(id("attachment-photos").waitForNonExistence(timeout: 4))
    open()
    XCTAssertTrue(id("attachment-camera").exists)
  }
  // Exercise real hit testing even when a platform view masks the UIKit
  // accessibility subtree. Geometry is for the dedicated portrait fixture.
  func testRecordedKeyboardTransition() throws {
    try XCTSkipUnless(app.frame.size == CGSize(width: 430, height: 932))
    let plus = id("astrion.attach")
    XCTAssertTrue(plus.waitForExistence(timeout: 5))
    point(app.frame.midX, plus.frame.midY).tap()
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
    let raised = plus.frame
    point(raised.midX, raised.midY).tap()
    XCTAssertTrue(keyboard.exists)
    save("raised-plus")
    point(raised.minX + 100, raised.maxY - 106).tap()
    XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))
    save("secondary-after-keyboard")
    point(214, 583).tap()
    save("selected-before-landing")
    point(350, 875).tap()
    XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
    XCTAssertTrue(item("移除").waitForExistence(timeout: 4))
    save("recorded-landing")
  }

  func testRecordedSelectionFromRest() throws {
    try XCTSkipUnless(app.frame.size == CGSize(width: 430, height: 932))
    let plus = id("astrion.attach")
    XCTAssertTrue(plus.waitForExistence(timeout: 5))
    let resting = plus.frame
    point(resting.midX, resting.midY).tap()
    save("rest-menu")
    point(resting.minX + 100, resting.maxY - 106).tap()
    save("rest-gallery")
    point(214, 583).tap()
    save("rest-selected")
    point(350, 875).tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
    XCTAssertTrue(item("移除").waitForExistence(timeout: 4))
    save("rest-landing")
  }

  func testPrimaryMenuPreservesKeyboardUntilSecondaryAction() {
    let plus = id("astrion.attach")
    XCTAssertTrue(plus.waitForExistence(timeout: 5))
    let resting = plus.frame
    point(app.frame.midX, resting.midY).tap()
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
    let raised = plus.frame
    let keyboardTop = keyboard.frame.minY
    XCTAssertGreaterThan(keyboard.frame.height, 100)
    XCTAssertLessThan(raised.maxY, keyboardTop)
    XCTAssertLessThan(raised.midY, resting.midY - 100)
    save("keyboard-raised")

    for attempt in 0..<2 {
      open()
      XCTAssertTrue(keyboard.exists)
      XCTAssertEqual(keyboard.frame.minY, keyboardTop, accuracy: 1)
      let menu = id("attachment-surface")
      XCTAssertTrue(menu.exists)
      XCTAssertEqual(menu.frame.maxY, raised.maxY, accuracy: 1)
      XCTAssertLessThan(menu.frame.maxY, keyboardTop)
      save("keyboard-primary-\(attempt)")
      if attempt == 0 {
        point(app.frame.maxX - 20, 220).tap()
        XCTAssertTrue(id("attachment-photos").waitForNonExistence(timeout: 4))
        XCTAssertTrue(keyboard.exists)
        XCTAssertEqual(keyboard.frame.minY, keyboardTop, accuracy: 1)
        XCTAssertEqual(plus.frame.maxY, raised.maxY, accuracy: 1)
        save("keyboard-cancelled")
      }
    }
    gallery()
    XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))
    save("keyboard-secondary")
    item("返回").tap()
    XCTAssertTrue(id("attachment-photos").waitForExistence(timeout: 3))
    point(app.frame.maxX - 20, 220).tap()
    XCTAssertTrue(id("attachment-photos").waitForNonExistence(timeout: 4))
    XCTAssertEqual(plus.frame.maxY, resting.maxY, accuracy: 1)
  }

  func testScrolledTranscriptAndSingleSelection() {
    XCTAssertTrue(id("astrion.attach").waitForExistence(timeout: 5))
    let x = app.frame.midX
    point(x, 220).press(forDuration: 0.05, thenDragTo: point(x, app.frame.height - 235))
    save("scrolled-before")
    open()
    save("scrolled-menu")
    gallery()
    item("照片 8").tap()
    item("添加 (1)").tap()
    XCTAssertTrue(id("recent-photos").waitForNonExistence(timeout: 6))
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 4))
    XCTAssertEqual(app.descendants(matching: .any).matching(NSPredicate(format: "label == '移除'")).count, 1)
    save("scrolled-landed")
  }

  func testSystemFilesCanCancelAndReturnToMenu() {
    let plus = id("astrion.attach")
    XCTAssertTrue(plus.waitForExistence(timeout: 5))
    point(app.frame.midX, plus.frame.midY).tap()
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
    open()
    XCTAssertTrue(keyboard.exists)
    id("attachment-files").tap()
    XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))
    let cancel = app.buttons.matching(NSPredicate(format: "label IN %@", ["取消", "Cancel"])).firstMatch
    XCTAssertTrue(cancel.waitForExistence(timeout: 6))
    XCTAssertTrue(cancel.isHittable)
    cancel.tap()
    XCTAssertTrue(cancel.waitForNonExistence(timeout: 5))
    XCTAssertTrue(id("attachment-photos").isHittable)
    gallery()
  }

  func testOrderedSelectionAndLanding() {
    open()
    gallery()
    item("照片 2").tap()
    item("照片 4").tap()
    XCTAssertTrue(item("添加 (2)").waitForExistence(timeout: 3))
    XCTAssertEqual(item("照片 2").value as? String, "1")
    XCTAssertEqual(item("照片 4").value as? String, "2")
    item("照片 2").tap()
    XCTAssertTrue(item("添加 (1)").waitForExistence(timeout: 3))
    XCTAssertEqual(item("照片 4").value as? String, "1")
    item("照片 1").tap()
    save("two-selected")
    item("添加 (2)").tap()
    XCTAssertTrue(id("recent-photos").waitForNonExistence(timeout: 6), app.debugDescription)
    XCTAssertTrue(item("移除").waitForExistence(timeout: 4), app.debugDescription)
    XCTAssertEqual(app.descendants(matching: .any).matching(NSPredicate(format: "label == '移除'")).count, 2)
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 4))
    save("landed")
    open()
    XCTAssertTrue(app.keyboards.firstMatch.exists)
    gallery()
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 4))
    item("照片 5").tap()
    item("添加 (1)").tap()
    XCTAssertTrue(id("recent-photos").waitForNonExistence(timeout: 6))
    XCTAssertEqual(app.descendants(matching: .any).matching(NSPredicate(format: "label == '移除'")).count, 3)
    save("third-landed")
  }
}
