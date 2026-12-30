import Photos
import PhotosUI
import UIKit

struct AttachmentAsset {
  let id: String
  let asset: PHAsset?
  let sample: UIImage?
  var video: Bool { asset?.mediaType == .video }
}

// A single picker owns the fetch, preheated first rows and outstanding requests.
final class AttachmentLibrary {
  let manager = PHCachingImageManager()
  private let imagesOnly: Bool
  private var generation = 0
  private var loading = false
  private var ready: [AttachmentAsset]?
  private var observers = [([AttachmentAsset]) -> Void]()
  static let size = CGSize(width: 384, height: 384)
  static let options: PHImageRequestOptions = {
    let options = PHImageRequestOptions()
    options.deliveryMode = .opportunistic
    options.resizeMode = .fast
    options.isNetworkAccessAllowed = true
    return options
  }()

  init(imagesOnly: Bool) { self.imagesOnly = imagesOnly }
  var status: PHAuthorizationStatus {
    #if DEBUG && targetEnvironment(simulator)
    if Self.samples { return .authorized }
    #endif
    if #available(iOS 14, *) { return PHPhotoLibrary.authorizationStatus(for: .readWrite) }
    return PHPhotoLibrary.authorizationStatus()
  }
  var limited: Bool {
    if #available(iOS 14, *) { return status == .limited }
    return false
  }
  var permitted: Bool { status == .authorized || limited }

  func prewarm() {
    guard permitted, !loading, ready == nil else { return }
    loading = true
    let token = generation, photosOnly = imagesOnly
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      let list = Self.fetch(photosOnly)
      DispatchQueue.main.async {
        guard let self, self.generation == token else { return }
        self.loading = false
        let items = self.permitted ? list : []
        self.ready = items
        self.manager.startCachingImages(for: items.prefix(12).compactMap(\.asset),
          targetSize: Self.size, contentMode: .aspectFill, options: Self.options)
        let callbacks = self.observers
        self.observers.removeAll()
        callbacks.forEach { $0(items) }
      }
    }
  }

  private static func fetch(_ photosOnly: Bool) -> [AttachmentAsset] {
    #if DEBUG && targetEnvironment(simulator)
    if samples { return syntheticAlbum() }
    #endif
    let options = PHFetchOptions()
    options.fetchLimit = 48
    options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
    let types = photosOnly ? [PHAssetMediaType.image.rawValue] : [PHAssetMediaType.image.rawValue, PHAssetMediaType.video.rawValue]
    options.predicate = NSPredicate(format: "mediaType IN %@", types)
    let result = PHAsset.fetchAssets(with: options)
    var items: [AttachmentAsset] = []
    result.enumerateObjects { asset, _, _ in
      items.append(AttachmentAsset(id: asset.localIdentifier, asset: asset, sample: nil))
    }
    return items
  }

  #if DEBUG && targetEnvironment(simulator)
  static var samples: Bool { ProcessInfo.processInfo.arguments.contains("-AstrionPreviewPhotos") }
  private static func syntheticAlbum() -> [AttachmentAsset] {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    return (0..<48).map { i in
      let image = UIGraphicsImageRenderer(size: size, format: format).image { ctx in
        let hue = CGFloat((i * 43 + 184) % 360) / 360
        UIColor(hue: hue, saturation: 0.5, brightness: 0.68, alpha: 1).setFill()
        ctx.fill(CGRect(origin: .zero, size: size))
        UIColor.systemYellow.setFill()
        ctx.cgContext.fillEllipse(in: CGRect(x: 32 + i * 42 % 240, y: 33 + i * 21 % 106, width: 66, height: 66))
        for j in 0..<3 {
          let path = UIBezierPath(); path.move(to: CGPoint(x: 0, y: 384))
          for k in 0...6 {
            let y = 149 + 35 * j + (i * 37 + k * 47 + j * 11) % 82
            path.addLine(to: CGPoint(x: k * 64, y: y))
          }
          path.addLine(to: CGPoint(x: 384, y: 384)); path.close()
          UIColor(hue: hue, saturation: 0.65, brightness: 0.53 - CGFloat(j) * 0.135, alpha: 1).setFill()
          path.fill()
        }
      }
      return AttachmentAsset(id: "fixture-\(i)", asset: nil, sample: image)
    }
  }
  #endif

  func load(_ completion: @escaping ([AttachmentAsset]) -> Void) {
    guard permitted else { completion([]); return }
    if let ready { completion(ready); return }
    observers.append(completion)
    prewarm()
  }

  func clearCache() {
    generation += 1
    ready = nil
    loading = false
    observers.removeAll()
    manager.stopCachingImagesForAllAssets()
  }
}

final class AttachmentCell: UICollectionViewCell {
  let thumbnail = UIImageView()
  let badge = UILabel()
  private let duration = UILabel()
  private let placeholder = UIImageView(image: UIImage(systemName: "photo"))
  private var request: PHImageRequestID?
  private weak var manager: PHCachingImageManager?
  private(set) var represented: String?

  override init(frame: CGRect) {
    super.init(frame: frame)
    isAccessibilityElement = true
    thumbnail.contentMode = .scaleAspectFill
    thumbnail.clipsToBounds = true
    thumbnail.layer.cornerRadius = 2.2
    placeholder.tintColor = .secondaryLabel
    placeholder.contentMode = .scaleAspectFit
    duration.font = .systemFont(ofSize: 12, weight: .medium)
    duration.textColor = .white
    duration.shadowColor = .black
    duration.shadowOffset = CGSize(width: 0, height: 1)
    badge.textAlignment = .center
    badge.textColor = .white
    badge.font = .systemFont(ofSize: 12, weight: .semibold)
    badge.adjustsFontSizeToFitWidth = true
    badge.layer.cornerRadius = 11.5
    badge.layer.borderWidth = 1.4
    badge.layer.borderColor = UIColor.white.cgColor
    badge.clipsToBounds = true
    [placeholder, thumbnail, duration, badge].forEach { contentView.addSubview($0) }
  }
  required init?(coder: NSCoder) { fatalError() }
  override func layoutSubviews() {
    super.layoutSubviews()
    thumbnail.bounds = contentView.bounds
    thumbnail.center = CGPoint(x: bounds.midX, y: bounds.midY)
    placeholder.frame = CGRect(x: bounds.midX - 10, y: bounds.midY - 10, width: 20, height: 20)
    badge.bounds = CGRect(x: 0, y: 0, width: 23, height: 23)
    badge.center = CGPoint(x: bounds.width - 20.5, y: 20.5)
    duration.sizeToFit()
    duration.frame.origin = CGPoint(x: bounds.width - duration.bounds.width - 8,
                                    y: bounds.height - duration.bounds.height - 8)
  }

  override func prepareForReuse() {
    super.prepareForReuse()
    reset()
  }
  func reset() {
    represented = nil
    if let request { manager?.cancelImageRequest(request) }
    request = nil
    thumbnail.image = nil
    placeholder.isHidden = false
  }
  func display(_ item: AttachmentAsset, in library: AttachmentLibrary, theme: AttachmentTheme) {
    if represented == item.id { return }
    reset()
    represented = item.id
    manager = library.manager
    badge.backgroundColor = theme.tint
    backgroundColor = theme.wash
    let seconds = Int(item.asset?.duration ?? 0)
    duration.text = item.video ? String(format: "%d:%02d", seconds / 60, seconds % 60) : nil
    setNeedsLayout()
    if let sample = item.sample { thumbnail.image = sample; placeholder.isHidden = true; return }
    guard let asset = item.asset else { return }
    request = library.manager.requestImage(for: asset, targetSize: AttachmentLibrary.size,
        contentMode: .aspectFill, options: AttachmentLibrary.options) { [weak self] image, info in
      guard let image, info?[PHImageCancelledKey] as? Bool != true else { return }
      DispatchQueue.main.async {
        guard let self, self.represented == item.id else { return }
        self.thumbnail.image = image
        self.placeholder.isHidden = true
      }
    }
  }
  func mark(_ number: Int?, animated: Bool) {
    badge.text = number.map(String.init)
    accessibilityValue = badge.text
    accessibilityTraits = number == nil ? [.button] : [.button, .selected]
    let animate = {
      self.badge.alpha = number == nil ? 0 : 1
      self.badge.transform = number == nil ? CGAffineTransform(scaleX: 0.01, y: 0.01) : .identity
      self.thumbnail.transform = number == nil ? .identity : CGAffineTransform(scaleX: 0.925, y: 0.925)
    }
    if animated { UIView.animate(withDuration: 0.16, delay: 0, options: [.beginFromCurrentState, .allowUserInteraction], animations: animate) }
    else { UIView.performWithoutAnimation(animate) }
  }
}

final class AttachmentGallery: UIViewController, UICollectionViewDataSource, UICollectionViewDelegate, PHPhotoLibraryChangeObserver {
  private weak var host: AttachmentWindow?
  private let album: AttachmentLibrary
  private let theme: AttachmentTheme
  private var items = [AttachmentAsset]()
  private var selected = [String]()
  private var generation = 0
  private var requesting = false
  private var validating = false
  private var observing = false
  private let layout = UICollectionViewFlowLayout()
  private lazy var grid = UICollectionView(frame: .zero, collectionViewLayout: layout)
  private let status = UILabel()
  private let activity = UIActivityIndicatorView(style: .medium)
  private lazy var back = AttachmentAction(theme, theme.text("返回", "Back"), symbol: "chevron.left") { [weak self] in self?.host?.back() }
  private lazy var accept = AttachmentAction(theme, theme.text("所有照片", "All photos")) { [weak self] in self?.choose() }
  private lazy var manage = AttachmentAction(theme, theme.text("管理访问", "Manage access")) { [weak self] in self?.editAccess() }
  private lazy var settings = AttachmentAction(theme, theme.text("打开设置", "Open Settings")) { [weak self] in self?.host?.openSettings() }

  init(host: AttachmentWindow) {
    self.host = host
    theme = host.theme
    album = host.album
    super.init(nibName: nil, bundle: nil)
  }
  required init?(coder: NSCoder) { fatalError() }
  deinit { if observing { PHPhotoLibrary.shared().unregisterChangeObserver(self) } }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = theme.cell
    layout.minimumInteritemSpacing = 2
    layout.minimumLineSpacing = 2
    grid.contentInsetAdjustmentBehavior = .never
    grid.alwaysBounceVertical = true
    grid.backgroundColor = theme.cell
    grid.accessibilityIdentifier = "recent-photos"
    grid.delegate = self
    grid.dataSource = self
    grid.register(AttachmentCell.self, forCellWithReuseIdentifier: "photo")
    status.textColor = .secondaryLabel
    status.font = .systemFont(ofSize: 15)
    status.numberOfLines = 0
    status.textAlignment = .center
    [grid, status, activity, settings, manage, back, accept].forEach { view.addSubview($0) }
    settings.isHidden = true
    manage.isHidden = true
    activity.startAnimating()
    refresh()
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    let w = view.bounds.width, h = view.bounds.height
    let top: CGFloat = manage.isHidden ? 0 : 62
    let inset = host?.bottomInset ?? 0
    grid.frame = CGRect(x: 0, y: top, width: w, height: max(1, h - top))
    grid.contentInset.bottom = inset + 66
    let pitch = max(1, floor((w - 4) * UIScreen.main.scale / 3) / UIScreen.main.scale)
    if layout.itemSize.width != pitch { layout.itemSize = CGSize(width: pitch, height: pitch) }
    let bottom = h - (inset > 31 ? inset - 14 : 17) - 46
    back.frame = CGRect(x: 20, y: bottom, width: 46, height: 46)
    let width = min(accept.preferredWidth, max(46,w - 96))
    accept.frame = CGRect(x: w - 23.7 - width, y: bottom, width: width, height: 46)
    manage.frame = CGRect(x: w - 14 - manage.preferredWidth, y: 14, width: manage.preferredWidth, height: 46)
    activity.center = CGPoint(x: w / 2, y: h / 2)
    status.frame = CGRect(x: 20, y: h / 2 - 62, width: max(1,w - 40), height: 68)
    settings.frame = CGRect(x: (w - settings.preferredWidth) / 2, y: h / 2 + 17, width: settings.preferredWidth, height: 46)
  }

  func refresh() {
    guard !requesting, let host, host.pane === self, !host.closing, !host.busy else { return }
    if album.status == .notDetermined {
      requesting = true
      let receive: (PHAuthorizationStatus) -> Void = { [weak self] _ in
        DispatchQueue.main.async { self?.requesting = false; self?.refresh() }
      }
      if #available(iOS 14, *) { PHPhotoLibrary.requestAuthorization(for: .readWrite, handler: receive) }
      else { PHPhotoLibrary.requestAuthorization(receive) }
      return
    }
    if !observing && album.permitted {
      #if DEBUG && targetEnvironment(simulator)
      if !AttachmentLibrary.samples { observe() }
      #else
      observe()
      #endif
    }
    generation += 1
    let current = generation
    album.load { [weak self] assets in
      guard let self, self.host?.pane === self, self.generation == current else { return }
      self.activity.stopAnimating()
      self.manage.isHidden = !self.album.limited
      self.settings.isHidden = self.album.permitted
      self.status.text = !assets.isEmpty ? nil : (self.album.permitted
        ? self.theme.text("暂无可显示的照片", "No photos to display")
        : self.theme.text("允许访问照片，或直接从系统相册选择", "Allow photo access or use the system picker"))
      let changed = self.items.map(\.id) != assets.map(\.id)
      let first = self.items.isEmpty
      self.items = assets
      let allowed = Set(assets.map(\.id))
      self.selected.removeAll { !allowed.contains($0) }
      if changed {
        self.grid.reloadData()
        if first && assets.count > 12 { self.grid.contentOffset.y = 6 }
      }
      self.refreshSelection(animated: false)
    }
  }

  private func observe() {
    observing = true
    PHPhotoLibrary.shared().register(self)
  }
  func photoLibraryDidChange(_ changeInstance: PHChange) {
    DispatchQueue.main.async { [weak self] in
      guard let self, self.host?.pane === self else { return }
      self.album.clearCache()
      self.refresh()
    }
  }
  private func editAccess() {
    if #available(iOS 15, *) {
      PHPhotoLibrary.shared().presentLimitedLibraryPicker(from: self) { [weak self] _ in
        DispatchQueue.main.async { self?.album.clearCache(); self?.refresh() }
      }
    } else if #available(iOS 14, *) {
      PHPhotoLibrary.shared().presentLimitedLibraryPicker(from: self)
    }
  }

  private func refreshSelection(animated: Bool) {
    let count = selected.count
    accept.configure(count == 0 ? theme.text("所有照片", "All photos") : theme.text("添加 (\(count))", "Add (\(count))"), primary: count > 0)
    for case let cell as AttachmentCell in grid.visibleCells {
      let number = cell.represented.flatMap { selected.firstIndex(of: $0) }.map { $0 + 1 }
      cell.mark(number, animated: animated && !theme.still)
    }
    view.setNeedsLayout()
  }

  func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int { items.count }
  func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath) -> UICollectionViewCell {
    let cell = collectionView.dequeueReusableCell(withReuseIdentifier: "photo", for: indexPath) as! AttachmentCell
    let item = items[indexPath.item]
    cell.display(item, in: album, theme: theme)
    cell.accessibilityLabel = (item.video ? theme.text("视频", "Video") : theme.text("照片", "Photo")) + " \(indexPath.item + 1)"
    cell.mark(selected.firstIndex(of: item.id).map { $0 + 1 }, animated: false)
    return cell
  }
  func collectionView(_ collectionView: UICollectionView, didSelectItemAt indexPath: IndexPath) {
    collectionView.deselectItem(at: indexPath, animated: false)
    guard let host, !host.busy, !validating, items.indices.contains(indexPath.item) else { return }
    let item = items[indexPath.item]
    if let index = selected.firstIndex(of: item.id) {
      selected.remove(at: index)
      theme.tap(); refreshSelection(animated: true); return
    }
    let ids = selected + [item.id]
    let videos = items.filter { $0.video && ids.contains($0.id) }.count
    validating = true
    let current = generation
    host.check(images: ids.count - videos, videos: videos) { [weak self] ok in
      guard let self else { return }
      self.validating = false
      guard ok, current == self.generation, self.host?.pane === self else { return }
      self.selected = ids
      self.theme.tap(); self.refreshSelection(animated: true)
    }
  }
  private func choose() {
    guard let host, !host.busy, !validating else { return }
    guard !selected.isEmpty else { host.openSystemAlbum(); return }
    let selection = selected.compactMap { id in items.first { $0.id == id } }
    guard selection.count == selected.count else { return }
    host.readAssets(selection)
  }
  func pending(_ value: Bool) {
    accept.loading = value
    manage.isEnabled = !value
    grid.isUserInteractionEnabled = !value
  }
  func source(_ id: String) -> (UIImage?, CGRect?) {
    guard let cell = grid.visibleCells.compactMap({ $0 as? AttachmentCell }).first(where: { $0.represented == id }) else { return (nil,nil) }
    return (cell.thumbnail.image, cell.thumbnail.convert(cell.thumbnail.bounds, to: host?.view))
  }
  func depart() {
    for case let cell as AttachmentCell in grid.visibleCells { cell.badge.isHidden = true }
  }
}
