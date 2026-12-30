import XCTest

// Isolate the menu handoff from the sidebar's independent swipe/close path.
final class ToolbarOnly: XCTestCase {
  // Same fixture, same route, no keyboard. Reverse the first-open cost in the second run.
  func testModelMenuFirst() { compareModelEntries([true, false, false, true]) }
  func testModelComposerFirst() { compareModelEntries([false, true, true, false]) }

  private func compareModelEntries(_ menuEntries: [Bool]) {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "com.cyjai.astrion.astrionMobile")
    app.launch()
    let model = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "6.3 Astra")).firstMatch
    let options = app.buttons["astrion.options"]
    let choice = app.buttons["模型与推理"].firstMatch
    let rail = app.descendants(matching: .any)["astrion.effort"]
    let close = app.buttons["关闭"].firstMatch
    // A nonempty, unsent fixture draft exposes the model button with the keyboard down.
    let field = app.textFields.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 8))
    if !model.exists {
      field.tap()
      XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
      field.typeText("test")
      app.coordinate(withNormalizedOffset: CGVector(dx: 0.03, dy: 0.34)).tap()
      XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
    }
    for viaMenu in menuEntries {
      XCTAssertTrue(options.waitForExistence(timeout: 8))
      XCTAssertTrue(model.waitForExistence(timeout: 5))
      XCTAssertFalse(app.keyboards.firstMatch.exists)
      XCTAssertFalse(rail.exists)
      if viaMenu {
        options.tap()
        XCTAssertTrue(choice.waitForExistence(timeout: 5))
        choice.tap()
      } else {
        XCTAssertTrue(model.isHittable)
        model.tap()
      }
      XCTAssertTrue(rail.waitForExistence(timeout: 6))
      XCTAssertTrue(close.waitForExistence(timeout: 4))
      XCTAssertTrue(rail.isHittable)
      XCTAssertFalse(app.keyboards.firstMatch.exists)
      close.tap()
      XCTAssertTrue(rail.waitForNonExistence(timeout: 5))
      XCTAssertTrue(close.waitForNonExistence(timeout: 5))
    }
  }

  func testAlternatingSheets() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "com.cyjai.astrion.astrionMobile")
    app.launch()
    let more = app.buttons["astrion.options"]
    let pin = app.switches["astrion.switch.在底部固定 Agent"]
    let effort = app.descendants(matching: .any)["astrion.effort"]
    let close = app.buttons["关闭"].firstMatch
    for label in ["设置", "模型与推理", "设置", "模型与推理"] {
      XCTAssertTrue(more.waitForExistence(timeout: 8))
      more.tap()
      let option = app.descendants(matching: .any).matching(
        NSPredicate(format: "label == %@", label)).firstMatch
      XCTAssertTrue(option.waitForExistence(timeout: 5))
      option.tap()
      let control = label == "设置" ? pin : effort
      guard control.waitForExistence(timeout: 6) else {
        XCTFail("Missing control for \(label)\n\(app.debugDescription)")
        return
      }
      XCTAssertTrue(close.waitForExistence(timeout: 4))
      XCTAssertTrue(control.isHittable)
      close.tap()
      XCTAssertTrue(control.waitForNonExistence(timeout: 5))
      XCTAssertTrue(close.waitForNonExistence(timeout: 5))
    }
  }
}
