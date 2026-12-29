import Flutter
import Photos
import PhotosUI
import UIKit

// Only confirmed items are staged. No original bytes cross the method channel.
final class AttachmentFileStore {
  private let directory = FileManager.default.temporaryDirectory
    .appendingPathComponent("astrion-picker-" + UUID().uuidString, isDirectory: true)
  private let lock = NSLock()
  private var closed = false

  func location(_ name: String) throws -> URL {
    lock.lock(); defer { lock.unlock() }
    guard !closed else { throw CocoaError(.userCancelled) }
    let folder = directory.appendingPathComponent(UUID().uuidString, isDirectory: true)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let leaf = (name as NSString).lastPathComponent
    let safe = ["", ".", "..", "/"].contains(leaf) ? "attachment" : leaf
    return folder.appendingPathComponent(safe, isDirectory: false)
  }
  func copy(_ file: URL, name: String? = nil) throws -> URL {
    guard file.isFileURL, try file.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else {
      throw CocoaError(.fileReadUnsupportedScheme)
    }
    let output = try location(name ?? file.lastPathComponent)
    try FileManager.default.copyItem(at: file, to: output)
    return output
  }
  func save(_ data: Data, name: String) throws -> URL {
    let url = try location(name)
    try data.write(to: url, options: .atomic)
    return url
  }
  func remove() {
    lock.lock(); defer { lock.unlock() }
    closed = true
    try? FileManager.default.removeItem(at: directory)
  }
  deinit { remove() }
}

struct AttachmentOrigin {
  let image: UIImage?
  let rect: CGRect?
  let camera: Bool
}

extension AttachmentWindow {
  func openSettings() {
    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
  }
  func check(images: Int, videos: Int, reply: @escaping (Bool) -> Void) {
    events.invokeMethod("check", arguments: ["images": images, "videos": videos]) { [weak self] result in
      guard let self, !self.closing else { return }
      if let message = result as? String, !message.isEmpty { self.show(message) }
      reply(result as? String == "")
    }
  }

  private func begin() -> Int? {
    guard !busy, !closing, !committed else { return nil }
    busy = true
    ticket += 1
    (pane as? AttachmentGallery)?.pending(true)
    (pane as? AttachmentCamera)?.pending(true)
    return ticket
  }
  private func valid(_ token: Int) -> Bool { !closing && busy && !committed && ticket == token }
  private func failed(_ token: Int, message: String? = nil) {
    guard valid(token) else { return }
    abortRead()
    show(message ?? theme.text("无法读取，请重新选择", "Couldn’t open this item. Try again."))
  }

  // The file reader may involve iCloud. Limit concurrency and preserve tap order.
  private func read(_ count: Int, assets: [AttachmentAsset] = [],
                    load: @escaping (Int, @escaping (URL?) -> Void) -> Void) {
    guard count > 0, let token = begin() else { return }
    var urls = [URL]()
    func next(_ host: AttachmentWindow) {
      guard host.valid(token) else { return }
      guard urls.count < count else { host.prepare(urls, token: token, assets: assets); return }
      load(urls.count) { [weak host] file in
        DispatchQueue.main.async {
          guard let host, host.valid(token) else { return }
          guard let file else { host.failed(token); return }
          urls.append(file)
          next(host)
        }
      }
    }
    next(self)
  }

  func readAssets(_ assets: [AttachmentAsset]) {
    let store = self.store
    read(assets.count, assets: assets) { index, complete in
      let item = assets[index]
      if let image = item.sample {
        DispatchQueue.global(qos: .userInitiated).async {
          guard let data = image.jpegData(compressionQuality: 0.94) else { complete(nil); return }
          complete(try? store.save(data, name: "image-\(index).jpg"))
        }
        return
      }
      guard let asset = item.asset else { complete(nil); return }
      let resources = PHAssetResource.assetResources(for: asset)
      let name = resources.first(where: { $0.type == .photo })?.originalFilename ?? "photo.jpg"
      if item.video {
        guard let resource = resources.first(where: { $0.type == .fullSizeVideo }) ?? resources.first(where: { $0.type == .video }),
              let url = try? store.location(resource.originalFilename) else { complete(nil); return }
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        PHAssetResourceManager.default().writeData(for: resource, toFile: url, options: options) { error in
          complete(error == nil ? url : nil)
        }
      } else {
        let options = PHImageRequestOptions()
        options.isNetworkAccessAllowed = true
        options.deliveryMode = .highQualityFormat
        options.version = .current
        PHImageManager.default().requestImageDataAndOrientation(for: asset, options: options) { data, _, _, info in
          guard info?[PHImageResultIsDegradedKey] as? Bool != true else { return }
          guard let data else { complete(nil); return }
          DispatchQueue.global(qos: .userInitiated).async { complete(try? store.save(data, name: name)) }
        }
      }
    }
  }

  func useCapture(_ data: Data, image: UIImage, rect: CGRect) {
    guard let token = begin() else { return }
    let store = self.store
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      let url = try? store.save(data, name: "photo-\(UUID().uuidString.prefix(8)).jpg")
      DispatchQueue.main.async {
        guard let self, self.valid(token) else { return }
        guard let url else { self.failed(token); return }
        self.prepare([url], token: token, camera: AttachmentOrigin(image: image, rect: rect, camera: true))
      }
    }
  }

  private func prepare(_ files: [URL], token: Int, assets: [AttachmentAsset] = [], camera: AttachmentOrigin? = nil) {
    guard valid(token), !files.isEmpty else { return }
    let entries: [[String: Any]] = files.enumerated().map { index, url in
      var entry: [String: Any] = ["path": url.path]
      if assets.indices.contains(index), assets[index].video, let gallery = pane as? AttachmentGallery {
        if let poster = gallery.source(assets[index].id).0?.jpegData(compressionQuality: 0.84) {
          entry["cover"] = FlutterStandardTypedData(bytes: poster)
          entry["seconds"] = Int(assets[index].asset?.duration ?? 0)
        }
      }
      return entry
    }
    events.invokeMethod("prepare", arguments: ["ticket": token, "files": entries]) { [weak self] result in
      guard let self, self.valid(token) else { return }
      guard let message = result as? String, message.isEmpty else { self.failed(token, message: result as? String); return }
      var origins = [AttachmentOrigin]()
      if let camera { origins = [camera] }
      else if let gallery = self.pane as? AttachmentGallery {
        for entry in assets {
          let (image, rect) = gallery.source(entry.id)
          origins.append(AttachmentOrigin(image: image, rect: rect, camera: false))
        }
      }
      let animate = !self.theme.still && !origins.isEmpty
      self.committed = true
      self.view.isUserInteractionEnabled = false
      self.events.invokeMethod("commit", arguments: ["ticket": token, "animate": animate]) { [weak self] reply in
        guard let self, !self.closing else { return }
        guard reply as? Bool == true, animate else { self.close(immediate: true); return }
        let animation = AttachmentLanding(host: self, origins: origins)
        self.landing = animation
        self.fadeGallery()
        animation.start()
      }
    }
  }

  func openDocuments() {
    guard !busy, !closing, presentedViewController == nil else { return }
    let picker = UIDocumentPickerViewController(documentTypes: ["public.item"], in: .import)
    picker.allowsMultipleSelection = theme.limit != 1
    picker.delegate = self
    events.invokeMethod("unfocus", arguments: nil)
    present(picker, animated: true)
  }
  func openSystemAlbum() {
    guard !busy, !closing, presentedViewController == nil else { return }
    if #available(iOS 14, *) {
      var config = PHPickerConfiguration()
      config.selectionLimit = theme.limit
      config.filter = theme.imagesOnly ? .images : .any(of: [.images, .videos])
      if #available(iOS 15, *) { config.selection = .ordered }
      let picker = PHPickerViewController(configuration: config)
      picker.delegate = self
      present(picker, animated: true)
    } else {
      presentLegacy(.photoLibrary)
    }
  }
  func openSystemCamera() { presentLegacy(.camera) }
  private func presentLegacy(_ type: UIImagePickerController.SourceType) {
    guard !busy, !closing, presentedViewController == nil, UIImagePickerController.isSourceTypeAvailable(type) else { return }
    let picker = UIImagePickerController()
    picker.sourceType = type
    if type == .photoLibrary && !theme.imagesOnly { picker.mediaTypes = ["public.image", "public.movie"] }
    picker.delegate = self
    picker.modalPresentationStyle = .fullScreen
    present(picker, animated: true)
  }
}

extension AttachmentWindow: UIDocumentPickerDelegate, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    guard !closing else { return }
    let store = self.store
    read(urls.count) { index, done in
      DispatchQueue.global(qos: .userInitiated).async {
        let url = urls[index]
        let scope = url.startAccessingSecurityScopedResource()
        defer { if scope { url.stopAccessingSecurityScopedResource() } }
        done(try? store.copy(url))
      }
    }
  }
  func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { picker.dismiss(animated: true) }
  func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
    let file = (info[.mediaURL] ?? info[.imageURL]) as? URL
    let image = info[.originalImage] as? UIImage
    picker.dismiss(animated: true) { [weak self] in
      guard let self, !self.closing else { return }
      let store = self.store
      self.read(1) { _, done in
        DispatchQueue.global(qos: .userInitiated).async {
          if let file { done(try? store.copy(file)) }
          else if let data = image?.jpegData(compressionQuality: 0.94) { done(try? store.save(data, name: "photo.jpg")) }
          else { done(nil) }
        }
      }
    }
  }
}

@available(iOS 14, *)
extension AttachmentWindow: PHPickerViewControllerDelegate {
  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true) { [weak self] in
      guard let self, !self.closing else { return }
      let store = self.store
      self.read(results.count) { index, done in
        let provider = results[index].itemProvider
        let type = provider.hasItemConformingToTypeIdentifier("public.movie") ? "public.movie" : "public.image"
        provider.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
          guard let url else { done(nil); return }
          // The provider's URL is valid only for the duration of this callback.
          done(try? store.copy(url))
        }
      }
    }
  }
}
