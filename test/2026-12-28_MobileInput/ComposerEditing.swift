import XCTest

// Run with the isolated menu_preview.dart fixture on the test simulator.
final class ComposerEditing: XCTestCase {
  private let app = XCUIApplication(bundleIdentifier: "com.cyjai.astrion.astrionMobile")

  private func item(_ names: [String]) -> XCUIElement {
    app.menuItems.matching(NSPredicate(format: "label IN %@", names)).firstMatch
  }

  func testKeyboardCycles() {
    continueAfterFailure = false
    app.launch()
    let field = app.textFields.firstMatch
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 8))
    let resting = field.frame.maxY
    for _ in 0..<2 {
      field.tap()
      XCTAssertTrue(keyboard.waitForExistence(timeout: 4))
      let separated = NSPredicate { _, _ in field.frame.maxY < keyboard.frame.minY }
      let ready = XCTNSPredicateExpectation(predicate: separated, object: nil)
      XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 2), .completed)
      print("KEYBOARD field=\(field.frame) keyboard=\(keyboard.frame)")
      app.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.28)).tap()
      XCTAssertTrue(keyboard.waitForNonExistence(timeout: 3))
      XCTAssertEqual(field.frame.maxY, resting, accuracy: 2)
    }
  }

  func testSelectAllAndEdit() {
    continueAfterFailure = false
    app.launch()
    let field = app.textFields.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 8))
    field.tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 4))
    let sample = "alpha bravo charlie"
    app.typeText(sample)
    let inside = field.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5))
    inside.press(forDuration: 0.8)
    let all = item(["Select All", "全选"])
    XCTAssertTrue(all.waitForExistence(timeout: 3))
    all.tap()
    let cut = item(["Cut", "剪切"])
    XCTAssertTrue(cut.waitForExistence(timeout: 3), "Select All must reveal Cut")
    inside.tap()
    Thread.sleep(forTimeInterval: 0.5)
    XCTAssertTrue(cut.waitForExistence(timeout: 2), "Tap on selection")
    inside.press(forDuration: 0.9)
    Thread.sleep(forTimeInterval: 0.5)
    XCTAssertTrue(cut.waitForExistence(timeout: 2), "Hold on selection")
    cut.tap()
    XCTAssertTrue(cut.waitForNonExistence(timeout: 3))
    XCTAssertNotEqual(field.value as? String, sample)
    field.press(forDuration: 0.8)
    let paste = item(["Paste", "粘贴", "貼上"])
    XCTAssertTrue(paste.waitForExistence(timeout: 3))
    paste.tap()
    XCTAssertTrue(paste.waitForNonExistence(timeout: 3))
    XCTAssertEqual(field.value as? String, sample)
  }
}
