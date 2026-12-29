import XCTest

final class LensGestures: XCTestCase {
  func testDragAndTap() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "@REF@")
    app.launch()
    XCTAssertEqual(app.frame.size, CGSize(width: 402, height: 874))
    func point(_ x: CGFloat, _ row: Int) -> XCUICoordinate {
      app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: CGFloat(125 + row * 121)))
    }
    Thread.sleep(forTimeInterval: 1)
    for row in 0..<6 {
      let offset: CGFloat = row == 2 ? 56 : (row == 5 ? 121.5 : 81)
      print("ROW", row, Date().timeIntervalSince1970)
      point(201 - offset, row).press(forDuration: 0.5, thenDragTo: point(201 + offset, row),
                                      withVelocity: XCUIGestureVelocity(rawValue: offset * 0.78),
                                      thenHoldForDuration: 0.28)
      Thread.sleep(forTimeInterval: 0.24)
    }
    for row in [1, 2, 3, 4] {
      let offset: CGFloat = row == 2 ? 56 : 81
      for x in [201 - offset, 201] {
        print("TAP", row, x, Date().timeIntervalSince1970)
        point(x, row).tap()
        Thread.sleep(forTimeInterval: 0.55)
      }
    }
  }
}
