import Flutter
import PDFKit
import UIKit
import WebKit

final class ReplyReaderFactory: NSObject, FlutterPlatformViewFactory {
  static let viewType = "com.cyjai.astrion.mobile/reader"
  private let messenger: FlutterBinaryMessenger
  init(messenger: FlutterBinaryMessenger) { self.messenger = messenger }
  func createArgsCodec() -> FlutterMessageCodec & NSObjectProtocol { FlutterStandardMessageCodec.sharedInstance() }
  func create(withFrame frame: CGRect, viewIdentifier id: Int64, arguments args: Any?) -> FlutterPlatformView {
    let options = args as? [String: Any] ?? [:]
    let page = (options["page"] as? Int) ?? 1
    if let path = options["pdfFile"] as? String {
      let file = URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath()
      let root = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
        .appendingPathComponent("astrion-transfers-v1", isDirectory: true).resolvingSymlinksInPath()
      let folder = file.deletingLastPathComponent()
      let allowed = folder.lastPathComponent.hasPrefix("file-") && folder.deletingLastPathComponent().path == root?.path
      return DocumentReader(frame: frame, document: allowed ? PDFDocument(url: file) : nil, page: page)
    }
    if let pdf = options["pdf"] as? FlutterStandardTypedData {
      return DocumentReader(frame: frame, document: PDFDocument(data: pdf.data), page: page)
    }
    return ReplyReader(frame: frame, channel: FlutterMethodChannel(name: "\(Self.viewType)/\(id)", binaryMessenger: messenger))
  }
}

private final class DocumentReader: NSObject, FlutterPlatformView, PDFViewDelegate {
  private let reader: PDFView
  init(frame: CGRect, document: PDFDocument?, page: Int) {
    reader = PDFView(frame: frame)
    super.init()
    reader.delegate = self
    reader.autoScales = true
    reader.document = document
    if let document = reader.document, let target = document.page(at: min(max(0, page - 1), max(0, document.pageCount - 1))) {
      reader.go(to: target)
    }
  }
  func pdfViewWillClick(onLink sender: PDFView, with url: URL) { /* No external navigation in a document. */ }
  func view() -> UIView { reader }
}

/// No shared browser profile, URL loading, message handlers or file access.
/// Only the size reported in the outer document title crosses into Flutter.
final class ReplyReader: NSObject, FlutterPlatformView, WKNavigationDelegate {
  private let web: WKWebView
  private let channel: FlutterMethodChannel
  private var observation: NSKeyValueObservation?
  private var ready = false
  private var pending: String?

  init(frame: CGRect, channel: FlutterMethodChannel) {
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = .nonPersistent()
    configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
    configuration.mediaTypesRequiringUserActionForPlayback = .all
    web = WKWebView(frame: frame, configuration: configuration)
    self.channel = channel
    super.init()
    web.navigationDelegate = self
    web.allowsLinkPreview = false
    web.isOpaque = false
    web.backgroundColor = .clear
    web.scrollView.backgroundColor = .clear
    web.scrollView.contentInsetAdjustmentBehavior = .never
    web.scrollView.bounces = false
    observation = web.observe(\.title, options: [.new]) { [weak self] view, _ in
      guard let title = view.title, title.hasPrefix("astrion-"), title.utf8.count < 64 else { return }
      self?.channel.invokeMethod("size", arguments: title)
    }
    channel.setMethodCallHandler { [weak self] call, result in
      guard let self, let payload = call.arguments as? String else { result(FlutterMethodNotImplemented); return }
      switch call.method {
      case "render": self.render(payload)
      case "update": self.update(payload)
      default: result(FlutterMethodNotImplemented); return
      }
      result(nil)
    }
  }

  func render(_ shell: String) {
    ready = false
    pending = nil
    web.loadHTMLString(shell, baseURL: nil)
  }

  func update(_ data: String) {
    pending = data
    flush()
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    ready = true
    flush()
  }

  private func flush() {
    guard ready, let pending else { return }
    self.pending = nil
    let data = Data(pending.utf8).base64EncodedString()
    web.evaluateJavaScript("window.astrionUpdate('\(data)')", completionHandler: nil)
  }

  func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
               decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
    let url = action.request.url?.absoluteString ?? ""
    let internalPage = action.navigationType == .other && action.targetFrame != nil && (url == "about:blank" || url == "about:srcdoc")
    decisionHandler(internalPage ? .allow : .cancel)
  }
  func view() -> UIView { web }
  deinit {
    observation?.invalidate()
    channel.setMethodCallHandler(nil)
    web.stopLoading()
    web.navigationDelegate = nil
  }
}
