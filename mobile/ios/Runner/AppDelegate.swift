import BackgroundTasks
import Flutter
import flutter_secure_storage
import UIKit
import UserNotifications

@main
@objc class AppDelegate: FlutterAppDelegate {
  private let alerts = TaskAlerts()
  private let menus = NativeMenus()
  private let attachments = AttachmentPresenter()
  private let keyboardGeometry = KeyboardGeometry()

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    GeneratedPluginRegistrant.register(with: self)
    if let registrar = registrar(forPlugin: "AstrionMaterials") {
      AppIcons.register(registrar.messenger())
      HistoryCipher.register(registrar.messenger())
      VideoCover.register(registrar.messenger())
      registrar.register(
        MaterialFactory(messenger: registrar.messenger()), withId: MaterialFactory.viewType)
      registrar.register(
        ReplyReaderFactory(messenger: registrar.messenger()), withId: ReplyReaderFactory.viewType)
    }
    UNUserNotificationCenter.current().delegate = self
    alerts.register(window?.rootViewController as? FlutterViewController)
    menus.register(window?.rootViewController as? FlutterViewController)
    attachments.register(window?.rootViewController as? FlutterViewController)
    keyboardGeometry.register(window?.rootViewController as? FlutterViewController)
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  override func applicationDidEnterBackground(_ application: UIApplication) {
    super.applicationDidEnterBackground(application)
    alerts.background()
  }

  override func applicationWillEnterForeground(_ application: UIApplication) {
    alerts.foreground()
    super.applicationWillEnterForeground(application)
  }

  override func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    let data = response.notification.request.content.userInfo
    DispatchQueue.main.async { [weak self] in
      if response.actionIdentifier == UNNotificationDefaultActionIdentifier {
        self?.alerts.open(data)
      }
      completionHandler()
    }
  }
}

/// All callbacks and engine ownership are serialized on the main queue.
/// The OS may defer or omit a refresh; neither mode needs an APNs entitlement.
private final class TaskAlerts {
  private let channelName = "com.cyjai.astrion.mobile/alerts"
  private let refreshID = (Bundle.main.bundleIdentifier ?? "") + ".activity"
  private let preferences = UserDefaults.standard
  private let center = UNUserNotificationCenter.current()
  private let scheduler = BGTaskScheduler.shared
  private var channel: FlutterMethodChannel?
  private var active: String?
  private var pending: String?
  private var refreshAvailable = false
  private var runner: FlutterEngine?
  private var worker: FlutterMethodChannel?
  private var completion: ((Bool) -> Void)?
  private var deadline: DispatchWorkItem?
  private var scope: String? { preferences.string(forKey: "alerts.scope") }
  private var enabled: Bool { preferences.bool(forKey: "alerts.enabled") && scope != nil }

  func register(_ controller: FlutterViewController?) {
    refreshAvailable = scheduler.register(forTaskWithIdentifier: refreshID, using: .main) {
      [weak self] task in
      guard let self = self, self.enabled else {
        task.setTaskCompleted(success: true)
        return
      }
      self.schedule()
      guard self.runner == nil, UIApplication.shared.applicationState == .background else {
        task.setTaskCompleted(success: true)
        return
      }
      self.poll { task.setTaskCompleted(success: $0) }
      task.expirationHandler = { [weak self, weak runner = self.runner] in
        DispatchQueue.main.async {
          if let runner = runner, self?.runner === runner { self?.finish(false) }
        }
      }
    }
    guard let controller = controller else { return }
    channel = FlutterMethodChannel(name: channelName, binaryMessenger: controller.binaryMessenger)
    channel?.setMethodCallHandler { [weak self] call, result in
      self?.handle(call, result)
    }
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    if call.method == "clear" {
      disable("")
      preferences.removeObject(forKey: "alerts.scope")
      active = nil
      result(nil)
      return
    }
    guard let args = call.arguments as? [String: Any],
          let target = args["scope"] as? String, target.count == 64 else {
      result(false)
      return
    }
    switch call.method {
    case "start":
      if target != scope { disable(target) }
      active = target
      center.getNotificationSettings { settings in
        DispatchQueue.main.async {
          let on = self.active == target && self.enabled && settings.authorizationStatus == .authorized
          var values: [String: Any] = ["enabled": on]
          if on {
            values["route"] = self.pending
            self.schedule()
          }
          if self.active == target { self.pending = nil }
          result(values)
        }
      }
    case "enable":
      guard active == target else { result(false); return }
      guard args["enabled"] as? Bool == true else {
        disable(target)
        result(false)
        return
      }
      center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
        DispatchQueue.main.async {
          guard self.active == target, self.scope == target else { result(false); return }
          if granted {
            self.preferences.set(true, forKey: "alerts.enabled")
            self.schedule()
          } else {
            self.disable(target)
          }
          result(granted)
        }
      }
    case "baseline":
      if target == scope, enabled, let value = args["value"] as? String {
        preferences.set(value, forKey: "alerts.value")
      }
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  func open(_ data: [AnyHashable: Any]) {
    guard enabled, let target = data["scope"] as? String, scope == target,
          let route = data["route"] as? String, route.count == 64 else { return }
    if active == target {
      channel?.invokeMethod("tap", arguments: route)
    } else {
      pending = route
    }
  }

  private func disable(_ target: String) {
    finish(false)
    preferences.set(target, forKey: "alerts.scope")
    preferences.set(false, forKey: "alerts.enabled")
    preferences.removeObject(forKey: "alerts.value")
    pending = nil
    center.removeAllDeliveredNotifications()
    center.removeAllPendingNotificationRequests()
    scheduler.cancel(taskRequestWithIdentifier: refreshID)
  }

  private func schedule() {
    guard refreshAvailable, enabled else { return }
    scheduler.getPendingTaskRequests { [weak self] requests in
      DispatchQueue.main.async {
        guard let self = self, self.enabled,
              !requests.contains(where: { $0.identifier == self.refreshID }) else { return }
        let request = BGAppRefreshTaskRequest(identifier: self.refreshID)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
        try? self.scheduler.submit(request)
      }
    }
  }

  func foreground() { finish(false) }

  func background() {
    guard enabled, runner == nil else { return }
    schedule()
    let application = UIApplication.shared
    let token = application.beginBackgroundTask(withName: "Check Astrion tasks") { [weak self] in
      self?.finish(false)
    }
    guard token != .invalid else { return }
    poll { _ in application.endBackgroundTask(token) }
  }

  private func poll(_ done: @escaping (Bool) -> Void) {
    guard enabled, runner == nil, let target = scope else { done(false); return }
    let engine = FlutterEngine(name: "astrion-alerts", project: nil, allowHeadlessExecution: true)
    completion = done
    runner = engine
    guard engine.run(withEntrypoint: "pollAlerts", libraryURI: "package:astrion_mobile/alerts/alerts.dart"),
          let registrar = engine.registrar(forPlugin: "FlutterSecureStoragePlugin") else {
      finish(false)
      return
    }
    FlutterSecureStoragePlugin.register(with: registrar)
    worker = FlutterMethodChannel(name: channelName + ".worker", binaryMessenger: engine.binaryMessenger)
    worker?.setMethodCallHandler { [weak self, weak engine] call, result in
      guard let self = self, let engine = engine, self.runner === engine else {
        result(nil)
        return
      }
      let live = self.enabled && self.scope == target && UIApplication.shared.applicationState == .background
      switch call.method {
      case "begin":
        let values = ["scope": target, "value": self.preferences.string(forKey: "alerts.value") ?? ""]
        result(live ? values : nil)
      case "publish":
        result(live && self.publish(target, call.arguments))
      case "finish":
        result(nil)
        DispatchQueue.main.async {
          if self.runner === engine { self.finish(call.arguments as? Bool == true) }
        }
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    let timer = DispatchWorkItem { [weak self, weak engine] in
      if let engine = engine, self?.runner === engine { self?.finish(false) }
    }
    deadline = timer
    DispatchQueue.main.asyncAfter(deadline: .now() + 24, execute: timer)
  }

  private func finish(_ success: Bool) {
    deadline?.cancel()
    deadline = nil
    worker?.setMethodCallHandler(nil)
    worker = nil
    runner?.destroyContext()
    runner = nil
    let done = completion
    completion = nil
    done?(success)
  }

  private func publish(_ target: String, _ arguments: Any?) -> Bool {
    guard let args = arguments as? [String: Any], args["scope"] as? String == target,
          let value = args["value"] as? String, let notices = args["notices"] as? [[String: String]] else {
      return false
    }
    for row in notices {
      guard let route = row["route"], let id = row["id"], let body = row["body"],
            route.count == 64, id.count == 64 else { continue }
      let content = UNMutableNotificationContent()
      let title = row["title"]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      content.title = title.isEmpty ? "Astrion Remote" : title
      content.body = body
      content.sound = .default
      content.userInfo = ["route": route, "scope": target]
      center.add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
    }
    preferences.set(value, forKey: "alerts.value")
    return true
  }
}
