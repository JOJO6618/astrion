import Flutter
import PDFKit
import UIKit
import WebKit
import XCTest
@testable import Runner

final class ReplyReaderTests: XCTestCase {
  private let bounds = CGRect(x: 0, y: 0, width: 360, height: 240)

  @MainActor
  private func host() throws -> FlutterViewController {
    try XCTUnwrap(UIApplication.shared.windows.first(where: { $0.isKeyWindow })?.rootViewController as? FlutterViewController)
  }

  // Read exactly the three files embedded in the app and use the production view factory.
  private func shell(scripts: Bool, ratio: Double? = nil) throws -> String {
    let directory = Bundle.main.bundleURL.appendingPathComponent("Frameworks/App.framework/flutter_assets/assets/reader")
    func load(_ name: String) throws -> String {
      try String(contentsOf: directory.appendingPathComponent(name), encoding: .utf8)
    }
    let content = """
      <div id="block" style="height:73px"></div>
      <script>
        let isolated = false;
        try { void parent.document.body; } catch (_) { isolated = true; }
        document.getElementById('block').style.height = isolated ? '137px' : '195px';
      </script>
      """
    let data: [String: Any] = ["id": 12, "scripts": scripts, "dark": false, "ratio": ratio as Any,
                               "body": content, "nonce": "MTIzNDU2Nzg5YWJjZGVm", "colors": ["text": "#333333"]]
    let payload = try JSONSerialization.data(withJSONObject: data, options: [.withoutEscapingSlashes])
    let config = String(decoding: payload, as: UTF8.self).replacingOccurrences(of: "<", with: "\\u003c")
    let script = try load("app.js").replacingOccurrences(of: "/*REPLY_DATA*/", with: config)
    return try load("frame.html").replacingOccurrences(of: "/*HOST_STYLE*/", with: load("style.css"))
      .replacingOccurrences(of: "/*HOST_SCRIPT*/", with: script)
  }

  @MainActor
  private func checkCard(scripts: Bool, expectedHeight: Int) async throws {
    let controller = try host()
    let factory = ReplyReaderFactory(messenger: controller.binaryMessenger)
    let reader = factory.create(withFrame: bounds, viewIdentifier: scripts ? 7501 : 7502, arguments: nil)
    let web = try XCTUnwrap(reader.view() as? WKWebView)
    controller.view.addSubview(web)
    defer { web.removeFromSuperview(); withExtendedLifetime(reader) {} }
    XCTAssertFalse(web.configuration.websiteDataStore.isPersistent)
    let landed = expectation(description: "Isolated document reports height")
    let expected = "astrion-12-\(expectedHeight)"
    let watch = web.observe(\.title, options: [.new]) { view, _ in
      if view.title == expected { landed.fulfill() }
    }
    defer { watch.invalidate() }
    web.loadHTMLString(try shell(scripts: scripts), baseURL: nil)
    await fulfillment(of: [landed], timeout: 8)
    XCTAssertEqual(web.title, expected)
  }

  @MainActor
  func testStaticCardMeasuresWithoutExecutingSuppliedScript() async throws {
    try await checkCard(scripts: false, expectedHeight: 73)
  }

  @MainActor
  func testInteractiveCardExecutesInsideOpaqueFrame() async throws {
    try await checkCard(scripts: true, expectedHeight: 137)
  }

  @MainActor
  private func stream(fixed: Bool) async throws {
    let controller = try host()
    let factory = ReplyReaderFactory(messenger: controller.binaryMessenger)
    let reader = try XCTUnwrap(factory.create(withFrame: bounds, viewIdentifier: fixed ? 7504 : 7505, arguments: nil) as? ReplyReader)
    let web = try XCTUnwrap(reader.view() as? WKWebView)
    controller.view.addSubview(web)
    defer { web.removeFromSuperview(); withExtendedLifetime(reader) {} }
    // The observer exists only in this synthetic document and records actual node identity.
    let probe = """
    new MutationObserver(() => {
      const block = document.getElementById('block');
      if (block && !window.originalBlock) window.originalBlock = block;
    }).observe(document, {childList:true,subtree:true});
    """
    web.configuration.userContentController.addUserScript(WKUserScript(source: probe, injectionTime: .atDocumentStart, forMainFrameOnly: false))
    let ratio: Double? = fixed ? 16.0 / 9.0 : nil
    func payload(_ id: Int, closed: Bool, dark: Bool = false) throws -> String {
      let content = """
      <div id="block" style="height:95px;overflow:hidden">引号 ' \" 🌿\n</div>
      <button style="display:none" onclick="this.dataset.used='yes'">touch</button>
      <script>
        window.runs = (window.runs || 0) + 1;
        const button = document.querySelector('button');
        button.click();
        const box = document.getElementById('block');
        const good = box === window.originalBlock && button.dataset.used === 'yes';
        box.style.height = good ? '165px' : '192px';
        addEventListener('astrion-ui-environment-change', () => {
          if (document.documentElement.style.colorScheme === 'dark') {
            box.style.height = good && window.runs === 1 ? '188px' : '210px';
          }
        });
      </script>
      """
      let config: [String: Any] = ["id": id, "body": content, "nonce": "MTIzNDU2Nzg5YWJjZGVm", "ratio": ratio as Any,
        "closed": closed, "scripts": closed && !fixed, "dark": dark, "colors": ["text": "#222222"]]
      return String(decoding: try JSONSerialization.data(withJSONObject: config), as: UTF8.self)
    }
    func observe(_ title: String) async {
      let reached = expectation(description: title)
      let watch = web.observe(\.title, options: [.initial, .new]) { view, _ in
        if view.title == title { reached.fulfill() }
      }
      await fulfillment(of: [reached], timeout: 5)
      watch.invalidate()
      XCTAssertEqual(web.title, title)
    }
    reader.render(try shell(scripts: false, ratio: ratio))
    reader.update(try payload(13, closed: false))
    reader.update(try payload(14, closed: false))
    await observe(fixed ? "astrion-14-349" : "astrion-14-95")
    let mark = try await web.evaluateJavaScript("window.originalFrame = document.querySelector('iframe'); window.initialDoc = originalFrame.srcdoc; true")
    XCTAssertEqual(mark as? Bool, true)
    reader.update(try payload(15, closed: true))
    await observe(fixed ? "astrion-15-349" : "astrion-15-165")
    reader.update(try payload(12, closed: false))
    reader.update(try payload(16, closed: true, dark: true))
    await observe(fixed ? "astrion-16-349" : "astrion-16-188")
    let same = try await web.evaluateJavaScript("window.originalFrame === document.querySelector('iframe') && originalFrame.srcdoc === initialDoc")
    XCTAssertEqual(same as? Bool, true)
  }

  @MainActor
  func testLiveUIRetainsNodesAndRunsOnceOnClose() async throws { try await stream(fixed: false) }

  @MainActor
  func testLiveHTMLKeepsFixedFrameAndDocument() async throws { try await stream(fixed: true) }

  @MainActor
  func testPDFResolvesPageReferenceInNativeView() throws {
    let controller = try host()
    let factory = ReplyReaderFactory(messenger: controller.binaryMessenger)
    let data = UIGraphicsPDFRenderer(bounds: bounds).pdfData { pdf in
      for label in ["one", "two"] {
        pdf.beginPage()
        (label as NSString).draw(at: CGPoint(x: 20, y: 30), withAttributes: nil)
      }
    }
    let reader = factory.create(withFrame: bounds, viewIdentifier: 7503,
      arguments: ["pdf": FlutterStandardTypedData(bytes: data), "page": 2] as [String: Any])
    let view = try XCTUnwrap(reader.view() as? PDFView)
    controller.view.addSubview(view)
    defer { view.removeFromSuperview(); withExtendedLifetime(reader) {} }
    view.layoutIfNeeded()
    let document = try XCTUnwrap(view.document)
    XCTAssertEqual(document.pageCount, 2)
    XCTAssertEqual(document.index(for: try XCTUnwrap(view.currentPage)), 1)
  }
}
