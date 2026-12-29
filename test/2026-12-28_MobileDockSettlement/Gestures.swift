import XCTest

final class SettlementGestures: XCTestCase {
  func testRestingGeometry() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "@REF@")
    app.launch()
    XCTAssertEqual(app.frame.size, CGSize(width: 402, height: 874))
    // Let the follow-up layout and any incorrectly scheduled animation finish.
    func settle() { Thread.sleep(forTimeInterval: 1.9) }
    settle()
    for (row, pitch) in [CGFloat(81), 77, 81, 64].enumerated() {
      let last = row == 0 ? 2 : 3
      func point(_ index: Int) -> XCUICoordinate {
        let x = 201 + (CGFloat(index) - CGFloat(last) / 2) * pitch
        return app.coordinate(withNormalizedOffset: .zero)
          .withOffset(CGVector(dx: x, dy: CGFloat(140 + 195 * row)))
      }
      point(1).tap()
      settle()
      point(1).press(forDuration: 0.5, thenDragTo: point(last),
                     withVelocity: XCUIGestureVelocity(rawValue: 112), thenHoldForDuration: 0.25)
      settle()
      point(0).tap()
      settle()
      point(0).press(forDuration: 0.65)
      settle()
    }
    Thread.sleep(forTimeInterval: 0.4)
  }
}
