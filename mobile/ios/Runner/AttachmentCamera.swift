import AVFoundation
import UIKit

/// The queue also serializes release against a second rapid visit to Camera.
private final class AttachmentCapture: NSObject, AVCapturePhotoCaptureDelegate {
  private static let queue = DispatchQueue(label: "astrion.attachments.capture", qos: .userInitiated)
  let session = AVCaptureSession()
  private let output = AVCapturePhotoOutput()
  private var current: AVCaptureDeviceInput?
  private var result: ((Data?) -> Void)?
  private var disposed = false

  func start(_ position: AVCaptureDevice.Position, completion: @escaping (Bool, Bool, Bool) -> Void) {
    Self.queue.async { [self] in
      guard !disposed else { return }
      let next = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: position)
      guard let device = next, let input = try? AVCaptureDeviceInput(device: device) else {
        DispatchQueue.main.async { completion(false, false, false) }; return
      }
      session.beginConfiguration()
      if session.canSetSessionPreset(.photo) { session.sessionPreset = .photo }
      let old = current
      if let old { session.removeInput(old) }
      if session.canAddInput(input) { session.addInput(input); current = input }
      else if let old, session.canAddInput(old) { session.addInput(old); current = old }
      else { current = nil }
      if !session.outputs.contains(output), session.canAddOutput(output) { session.addOutput(output) }
      session.commitConfiguration()
      let configured = current != nil && session.outputs.contains(output)
      if configured && !session.isRunning { session.startRunning() }
      let ok = configured && session.isRunning && current === input
      let opposite: AVCaptureDevice.Position = position == .back ? .front : .back
      let flip = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: opposite) != nil
      DispatchQueue.main.async { completion(ok, device.hasFlash, flip) }
    }
  }

  func take(_ orientation: AVCaptureVideoOrientation, flash: Bool, completion: @escaping (Data?) -> Void) {
    Self.queue.async { [self] in
      guard !disposed, session.isRunning, result == nil, let connection = output.connection(with: .video) else {
        DispatchQueue.main.async { completion(nil) }; return
      }
      if connection.isVideoOrientationSupported { connection.videoOrientation = orientation }
      if connection.isVideoMirroringSupported {
        connection.automaticallyAdjustsVideoMirroring = false
        connection.isVideoMirrored = current?.device.position == .front
      }
      let settings = AVCapturePhotoSettings(format: [AVVideoCodecKey: AVVideoCodecType.jpeg])
      if flash && output.supportedFlashModes.contains(.on) { settings.flashMode = .on }
      result = completion
      output.capturePhoto(with: settings, delegate: self)
    }
  }

  private func complete(_ data: Data?) {
    Self.queue.async { [self] in
      let callback = result
      result = nil
      DispatchQueue.main.async { callback?(data) }
    }
  }
  func photoOutput(_ output: AVCapturePhotoOutput, didFinishProcessingPhoto photo: AVCapturePhoto, error: Error?) {
    complete(error == nil ? photo.fileDataRepresentation() : nil)
  }
  func photoOutput(_ output: AVCapturePhotoOutput, didFinishCaptureFor resolvedSettings: AVCaptureResolvedPhotoSettings, error: Error?) {
    if error != nil { complete(nil) }
  }
  func stop(permanent: Bool) {
    Self.queue.async { [self] in
      disposed = disposed || permanent
      if session.isRunning { session.stopRunning() }
      if permanent { result = nil }
    }
  }
}

final class AttachmentCamera: UIViewController {
  private weak var host: AttachmentWindow?
  private let theme: AttachmentTheme
  private let capture = AttachmentCapture()
  private lazy var preview = AVCaptureVideoPreviewLayer(session: capture.session)
  private var previewObservation: NSKeyValueObservation?
  private let frozen = UIImageView()
  private var shot: Data?
  private var lens: AVCaptureDevice.Position = .back
  private var flash = false, hasFlash = false, canFlip = false
  private var configuring = false, capturing = false, stopped = false, ready = false
  private var revision = 0
  private let spinner = UIActivityIndicatorView(style: .large)
  private let errorText = UILabel()
  private let shutter = UIButton(type: .custom)
  private let shutterRing = UIView()
  private lazy var back = AttachmentAction(theme, theme.text("返回", "Back"), symbol: "chevron.left") { [weak self] in self?.goBack() }
  private lazy var confirm = AttachmentAction(theme, theme.text("使用照片", "Use photo"), symbol: "checkmark", handler: { [weak self] in self?.usePhoto() })
  private lazy var options = AttachmentAction(theme, theme.text("相机选项", "Camera options"), symbol: "ellipsis") { [weak self] in
    guard let self else { return }; self.optionsOpen.toggle(); self.updateButtons()
  }
  private lazy var flip = AttachmentAction(theme, theme.text("翻转相机", "Flip camera"), symbol: "camera.rotate") { [weak self] in self?.switchLens() }
  private lazy var flashButton = AttachmentAction(theme, theme.text("打开闪光灯", "Turn flash on"), symbol: "bolt.slash") { [weak self] in
    guard let self else { return }
    if self.hasFlash { self.flash.toggle() }
    else { self.host?.show(self.theme.text("当前镜头不支持闪光灯", "Flash unavailable for this lens")) }
    self.optionsOpen = false; self.updateButtons()
  }
  private var optionsOpen = false
  private lazy var retry = AttachmentAction(theme, theme.text("重试", "Try again")) { [weak self] in self?.request() }
  private lazy var settings = AttachmentAction(theme, theme.text("打开设置", "Open Settings")) { [weak self] in self?.host?.openSettings() }
  private lazy var system = AttachmentAction(theme, theme.text("系统相机", "System camera")) { [weak self] in self?.host?.openSystemCamera() }

  init(host: AttachmentWindow) {
    self.host = host
    theme = host.theme
    super.init(nibName: nil, bundle: nil)
  }
  required init?(coder: NSCoder) { fatalError() }
  deinit { capture.stop(permanent: true) }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = theme.cell
    preview.videoGravity = .resizeAspectFill
    preview.opacity = 0
    view.layer.addSublayer(preview)
    previewObservation = preview.observe(\.isPreviewing, options: [.new]) { [weak self] _, _ in
      DispatchQueue.main.async { self?.revealPreview() }
    }
    frozen.contentMode = .scaleAspectFill
    frozen.clipsToBounds = true
    shutter.accessibilityLabel = theme.text("拍照", "Take photo")
    shutter.addTarget(self, action: #selector(takePhoto), for: .touchUpInside)
    shutter.layer.cornerRadius = 30.5
    shutter.layer.borderWidth = 1
    shutter.layer.borderColor = UIColor.white.cgColor
    shutterRing.frame = CGRect(x: 4, y: 4, width: 53, height: 53)
    shutterRing.layer.cornerRadius = 26.5
    shutterRing.isUserInteractionEnabled = false
    shutterRing.backgroundColor = .white
    shutter.addSubview(shutterRing)
    confirm.configure(theme.text("使用照片", "Use photo"), symbol: "checkmark", primary: true)
    errorText.font = .systemFont(ofSize: 15)
    errorText.numberOfLines = 0
    errorText.textColor = .secondaryLabel
    errorText.textAlignment = .center
    [frozen, spinner, errorText, back, shutter, options, flip, flashButton, confirm, settings, retry, system].forEach { view.addSubview($0) }
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(pause), name: UIApplication.didEnterBackgroundNotification, object: nil)
    center.addObserver(self, selector: #selector(resume), name: UIApplication.didBecomeActiveNotification, object: nil)
    center.addObserver(self, selector: #selector(resume), name: .AVCaptureSessionInterruptionEnded, object: capture.session)
    center.addObserver(self, selector: #selector(runtimeFailure), name: .AVCaptureSessionRuntimeError, object: capture.session)
    request()
  }

  private var orientation: AVCaptureVideoOrientation {
    switch view.window?.windowScene?.interfaceOrientation {
    case .landscapeLeft: return .landscapeLeft
    case .landscapeRight: return .landscapeRight
    case .portraitUpsideDown: return .portraitUpsideDown
    default: return .portrait
    }
  }
  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    let w = view.bounds.width, h = view.bounds.height, safe = host?.bottomInset ?? 0
    CATransaction.begin(); CATransaction.setDisableActions(true)
    preview.frame = view.bounds
    if preview.connection?.isVideoOrientationSupported == true { preview.connection?.videoOrientation = orientation }
    CATransaction.commit()
    frozen.frame = view.bounds
    spinner.center = CGPoint(x: w / 2, y: h / 2)
    let y = h - (safe > 31 ? safe - 22 : 12) - 30.5
    back.frame = CGRect(x: 20, y: y - 23, width: 46, height: 46)
    shutter.frame = CGRect(x: w / 2 - 30.5, y: y - 30.5, width: 61, height: 61)
    options.frame = CGRect(x: w - 66, y: y - 23, width: 46, height: 46)
    confirm.frame = options.frame
    flashButton.frame = options.frame.offsetBy(dx: 0, dy: -64)
    flip.frame = flashButton.frame.offsetBy(dx: 0, dy: -53)
    errorText.frame = CGRect(x: 20, y: h / 2 - 70, width: max(1, w - 40), height: 58)
    for action in [settings, retry] {
      action.frame = CGRect(x: (w - action.preferredWidth) / 2, y: h / 2 - 5, width: action.preferredWidth, height: 46)
    }
    system.frame = CGRect(x: (w - system.preferredWidth) / 2, y: h / 2 + 49, width: system.preferredWidth, height: 46)
  }

  private func revealPreview() {
    guard !stopped, shot == nil, preview.isPreviewing else { return }
    if preview.opacity == 0 {
      CATransaction.begin()
      CATransaction.setAnimationDuration(theme.still ? 0 : 0.13)
      preview.opacity = 1
      CATransaction.commit()
    }
    updateButtons()
  }

  private func updateButtons() {
    let still = shot != nil
    let active = !still && ready && !configuring && preview.isPreviewing
    let pending = !still && (configuring || ready)
    view.backgroundColor = pending ? UIColor(white: 0.16, alpha: 1) : theme.cell
    spinner.color = pending ? .white : theme.ink
    frozen.isHidden = !still
    shutter.isHidden = !pending
    shutter.isEnabled = active && !capturing
    shutter.alpha = active ? 1 : 0.6
    confirm.isHidden = !still
    options.isHidden = !pending
    options.isEnabled = active && !capturing
    back.configure(still ? theme.text("重拍", "Retake") : theme.text("返回", "Back"), symbol: still ? "arrow.counterclockwise" : "chevron.left")
    options.configure(theme.text("相机选项", "Camera options"), symbol: optionsOpen ? "xmark" : (flash ? "bolt.fill" : "ellipsis"))
    flashButton.configure(flash ? theme.text("关闭闪光灯", "Turn flash off") : theme.text("打开闪光灯", "Turn flash on"), symbol: flash ? "bolt.fill" : "bolt.slash")
    flashButton.isHidden = !active || !optionsOpen
    flip.isHidden = flashButton.isHidden || !canFlip
    (pending && !active) || capturing ? spinner.startAnimating() : spinner.stopAnimating()
    let denied = AVCaptureDevice.authorizationStatus(for: .video) != .authorized
    let failed = !still && !configuring && !ready
    errorText.isHidden = !failed
    errorText.text = denied ? theme.text("请在设置中允许使用相机", "Allow camera access in Settings") : theme.text("无法打开相机", "Camera unavailable")
    settings.isHidden = !failed || !denied
    retry.isHidden = !failed || denied
    system.isHidden = !failed || denied || !UIImagePickerController.isSourceTypeAvailable(.camera)
  }
  private func request() {
    guard !stopped, !configuring, shot == nil else { return }
    switch AVCaptureDevice.authorizationStatus(for: .video) {
    case .authorized: start(lens)
    case .notDetermined:
      configuring = true; updateButtons()
      AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
        DispatchQueue.main.async {
          guard let self, !self.stopped else { return }
          self.configuring = false
          if granted { self.start(self.lens) } else { self.updateButtons() }
        }
      }
    default: ready = false; updateButtons()
    }
  }
  private func start(_ target: AVCaptureDevice.Position) {
    guard !stopped, UIApplication.shared.applicationState == .active else { return }
    revision += 1
    let epoch = revision
    configuring = true; optionsOpen = false; updateButtons()
    capture.start(target) { [weak self] ok, flash, flip in
      guard let self, self.revision == epoch, !self.stopped else { return }
      self.configuring = false
      if !ok && target != self.lens { self.start(self.lens); return }
      self.ready = ok
      self.lens = target
      self.hasFlash = flash
      self.canFlip = flip
      self.flash = false
      self.view.setNeedsLayout()
      self.updateButtons()
      if ok { self.revealPreview() }
    }
  }
  @objc private func runtimeFailure() {
    DispatchQueue.main.async { [weak self] in
      guard let self, !self.stopped, self.shot == nil else { return }
      self.ready = false; self.capturing = false; self.configuring = false; self.updateButtons()
    }
  }
  @objc private func pause() {
    revision += 1
    configuring = false; capturing = false; ready = false
    capture.stop(permanent: false)
  }
  @objc private func resume() {
    DispatchQueue.main.async { [weak self] in
      guard let self, !self.ready, !self.stopped, self.shot == nil, !self.configuring else { return }
      self.request()
    }
  }
  func stopCamera() {
    stopped = true
    previewObservation = nil
    revision += 1
    capture.stop(permanent: true)
  }
  private func switchLens() {
    guard ready, !capturing, !configuring else { return }
    start(lens == .back ? .front : .back)
  }
  @objc private func takePhoto() {
    guard ready, !capturing, !stopped else { return }
    if theme.haptics { UIImpactFeedbackGenerator(style: .medium).impactOccurred() }
    capturing = true; optionsOpen = false; updateButtons()
    let token = revision
    capture.take(orientation, flash: flash) { [weak self] data in
      guard let self, !self.stopped, self.revision == token else { return }
      self.capturing = false
      if let data, let image = UIImage(data: data) {
        self.frozen.image = image
        self.shot = data
        self.capture.stop(permanent: false)
        self.ready = false
      } else { self.host?.show(self.theme.text("拍摄失败，请重试", "Couldn’t take a photo. Try again.")) }
      self.updateButtons()
    }
  }
  private func goBack() {
    if shot == nil { host?.back(); return }
    guard host?.busy == false else { return }
    shot = nil
    frozen.image = nil
    request()
  }
  private func usePhoto() {
    guard let shot, let image = frozen.image else { return }
    host?.useCapture(shot, image: image, rect: frozen.convert(frozen.bounds, to: host?.view))
  }
  func pending(_ value: Bool) { confirm.loading = value; back.isEnabled = !value }
}
