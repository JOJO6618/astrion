import XCTest

final class PlusTest: XCTestCase {
    private func tap(_ app: XCUIApplication, _ x: CGFloat, _ y: CGFloat) {
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y)).tap()
    }

    func testNative() {
        continueAfterFailure = false
        let app = XCUIApplication(bundleIdentifier: "org.example.AstrionPlusLab1228")
        app.launch()
        for (i, y) in [180,315,450,585].enumerated() {
            tap(app, 44, CGFloat(y))
            XCTAssertTrue(app.staticTexts["Photos"].waitForExistence(timeout: 2) || app.buttons["Photos"].exists)
            tap(app, 362, 112)
            print("dismissed-native-\(i)")
            Thread.sleep(forTimeInterval: 2.6)
        }
    }

    private func start() -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication(bundleIdentifier: "com.cyjai.astrion.astrionMobile")
        app.launch()
        XCTAssertTrue(app.buttons["astrion.attach"].waitForExistence(timeout: 12))
        return app
    }

    func testPhone() {
        let app = start()
        let plus = app.buttons["astrion.attach"]
        let field = app.textFields.firstMatch
        for hasText in [false, true] {
            tap(app, 178, plus.frame.midY)
            XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 3))
            if hasText { field.typeText("draft") }
            tap(app, 337, 211)
            Thread.sleep(forTimeInterval: 2.8)
            print("keyboard-hidden-\(hasText) \(plus.frame)")
            plus.tap()
            Thread.sleep(forTimeInterval: 0.65)
            tap(app, 342, 215)
            print("menu-dismiss-\(hasText)")
            Thread.sleep(forTimeInterval: 3.4)
        }
    }

    func testFocused() {
        let app = start()
        let plus = app.buttons["astrion.attach"]
        for draft in [false,true] {
            tap(app, 175, plus.frame.midY)
            XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 3))
            if draft { app.textFields.firstMatch.typeText("draft") }
            let y = plus.frame.midY
            print("plus-open-\(draft) \(y)")
            plus.tap()
            Thread.sleep(forTimeInterval: 0.6)
            tap(app, 358, 125)
            Thread.sleep(forTimeInterval: 2.8)
            XCTAssertTrue(app.keyboards.firstMatch.exists)
            tap(app, 355, 207)
            Thread.sleep(forTimeInterval: 3.2)
            print("plus-rest-\(draft) \(plus.frame)")
        }
    }

    func testDismiss() {
        let app = start()
        let plus = app.buttons["astrion.attach"]
        for point in [CGPoint(x: 354, y: 190), CGPoint(x: 342, y: 215), CGPoint(x: 354, y: 190)] {
            plus.tap()
            Thread.sleep(forTimeInterval: 0.7)
            tap(app, point.x, point.y)
            Thread.sleep(forTimeInterval: 2.8)
            XCTAssertTrue(plus.exists)
        }
    }

    func testSidebar() {
        let app = start()
        for _ in 0..<3 {
            app.buttons["astrion.sidebar"].tap()
            Thread.sleep(forTimeInterval: 0.7)
            tap(app, 386, 312)
            Thread.sleep(forTimeInterval: 0.7)
        }
    }
}
