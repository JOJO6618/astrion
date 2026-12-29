import 'dart:math' as math;
import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:flutter_image_compress/flutter_image_compress.dart';
import 'package:image_picker/image_picker.dart'
    show ImagePicker, ImageSource, XFile;
import 'package:mime/mime.dart';
import 'package:photo_manager/photo_manager.dart';

import '../data/entities.dart';

enum PickIssue {
  count,
  videoCount,
  documents,
  size,
  format,
  unreadable,
  flash,
  capture,
}

/// Thumbnails are loaded lazily. The full-resolution file, possibly in iCloud,
/// is requested only for the assets the user actually confirms.
class GalleryPhoto {
  const GalleryPhoto({
    required this.id,
    required this.thumbnail,
    required this.open,
    this.seconds,
  });

  final String id;
  final Future<Uint8List?> Function() thumbnail;
  final Future<XFile> Function() open;
  final int? seconds;

  factory GalleryPhoto.fromAsset(AssetEntity asset) => GalleryPhoto(
    id: asset.id,
    seconds: asset.type == AssetType.video ? asset.duration : null,
    thumbnail: () => asset.thumbnailDataWithSize(
      const ThumbnailSize.square(384),
      quality: 88,
    ),
    open: () async {
      final file = await asset.file;
      if (file == null) throw PickIssue.unreadable;
      return XFile(file.path, name: asset.title);
    },
  );
}

typedef Recents = ({bool denied, bool limited, List<GalleryPhoto> photos});

/// Platform entry points are separate from the tray's transition/selection state.
class AttachmentSource {
  const AttachmentSource();

  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async {
    final type = imagesOnly ? RequestType.image : RequestType.common;
    final options = PermissionRequestOption(
      androidPermission: AndroidPermission(type: type, mediaLocation: false),
    );
    final grant = request
        ? await PhotoManager.requestPermissionExtend(requestOption: options)
        : await PhotoManager.getPermissionState(requestOption: options);
    if (!grant.hasAccess) {
      return (denied: true, limited: false, photos: const <GalleryPhoto>[]);
    }
    final assets = await PhotoManager.getAssetListPaged(
      page: 0,
      pageCount: 48,
      type: type,
    );
    return (
      denied: false,
      limited: grant.isLimited,
      photos: assets.map(GalleryPhoto.fromAsset).toList(),
    );
  }

  Future<void> editAccess(bool imagesOnly) => PhotoManager.presentLimited(
    type: imagesOnly ? RequestType.image : RequestType.common,
  );

  Future<void> settings() => PhotoManager.openSetting();

  Future<List<XFile>> album(int count, bool imagesOnly) async {
    final picker = ImagePicker();
    if (count == 1) {
      final result = imagesOnly
          ? await picker.pickImage(
              source: ImageSource.gallery,
              requestFullMetadata: false,
            )
          : await picker.pickMedia(requestFullMetadata: false);
      return [if (result != null) result];
    }
    final limit = count == 0 ? null : count;
    return imagesOnly
        ? picker.pickMultiImage(limit: limit, requestFullMetadata: false)
        : picker.pickMultipleMedia(limit: limit, requestFullMetadata: false);
  }

  Future<List<XFile>> documents(int count) async {
    // A Files picker can also browse image/video files in cloud providers.
    // FileType.media would reopen Photos on iOS instead.
    final result = await FilePicker.platform.pickFiles(
      allowMultiple: count != 1,
    );
    return result?.xFiles ?? const [];
  }

  Future<XFile?> systemCamera() => ImagePicker().pickImage(
    source: ImageSource.camera,
    requestFullMetadata: false,
  );

  Future<Uint8List?> jpeg(XFile file) => FlutterImageCompress.compressWithFile(
    file.path,
    minWidth: 2048,
    minHeight: 2048,
    quality: 89,
  );
}

class AttachmentPolicy {
  const AttachmentPolicy({
    required this.remaining,
    required this.perFileLimit,
    required this.imagesOnly,
    required this.mediaOnly,
    this.existing = const [],
    required this.source,
  });

  // Chat counts every attachment. Agent and Asta only count ordinary files.
  final int? remaining;
  final int perFileLimit;
  final bool imagesOnly;
  final bool mediaOnly;
  final List<PickedFile> existing;
  final AttachmentSource source;

  Future<List<PickedFile>> readSelection(
    List<XFile> selected,
    bool Function() current,
  ) async {
    final limit = remaining;
    if (limit != null && selected.length > limit) throw PickIssue.count;
    final files = <PickedFile>[];
    var videos = existing.where((file) => file.video).length;
    var documents = existing.where((file) => !file.image && !file.video).length;
    for (final file in selected) {
      if (!current()) return const [];
      final picked = await read(file);
      if (limit != null && picked.video && ++videos > 1) {
        throw PickIssue.videoCount;
      }
      if (!picked.image && !picked.video && ++documents > 9) {
        throw PickIssue.documents;
      }
      files.add(picked);
    }
    return files;
  }

  static const _imageExtensions = {
    'image/jpeg': 'jpg',
    'image/png': 'png',
    'image/webp': 'webp',
    'image/gif': 'gif',
    'image/bmp': 'bmp',
  };
  static const _videos = {'video/mp4', 'video/quicktime', 'video/webm'};
  static const _conversion = {
    'image/heic',
    'image/heif',
    'image/avif',
    'image/tiff',
  };

  String _name(String filename, String? extension) {
    final name = filename
        .split(RegExp(r'[/\\]'))
        .last
        .replaceAll(RegExp(r'[\x00-\x1f"<>]'), '')
        .trim();
    final safe = name.isEmpty || name == '.' || name == '..'
        ? 'attachment'
        : name;
    if (extension == null) return safe;
    final dot = safe.lastIndexOf('.');
    final suffix = dot < 0 ? '' : safe.substring(dot + 1).toLowerCase();
    if (suffix == extension || (extension == 'jpg' && suffix == 'jpeg')) {
      return safe;
    }
    return '${dot > 0 ? safe.substring(0, dot) : safe}.$extension';
  }

  Future<PickedFile> read(XFile file) async {
    final length = await file.length();
    if (length == 0) throw PickIssue.unreadable;
    final preview = await file
        .openRead(0, math.min(64, length))
        .fold(<int>[], (acc, bytes) => acc..addAll(bytes));
    var mime =
        lookupMimeType(file.name, headerBytes: preview) ??
        file.mimeType ??
        'application/octet-stream';
    if (preview.length >= 12 && String.fromCharCodes(preview, 4, 8) == 'ftyp') {
      // An iOS HEIF photo shares its container with QuickTime and MP4.
      mime = switch (String.fromCharCodes(preview, 8, 12)) {
        'heic' || 'heix' || 'mif1' || 'avif' || 'avis' => 'image/heic',
        'qt  ' => 'video/quicktime',
        _ => mime,
      };
    }
    final big = length > perFileLimit;
    final convert =
        _conversion.contains(mime) ||
        (big && _imageExtensions.containsKey(mime) && mime != 'image/gif');
    if (big && !convert) throw PickIssue.size;
    if (convert) mime = 'image/jpeg';
    if ((imagesOnly || mediaOnly) &&
        !_imageExtensions.containsKey(mime) &&
        (imagesOnly || !_videos.contains(mime))) {
      throw PickIssue.format;
    }
    final name = _name(file.name, _imageExtensions[mime]);
    final deferred =
        remaining == null && file.path.isNotEmpty && length > 256 * 1024;
    final modified = deferred ? await file.lastModified() : null;
    final maxBytes = perFileLimit;
    final converter = source;
    Future<Uint8List> original() async {
      if (modified != null &&
          (await file.length() != length ||
              await file.lastModified() != modified)) {
        throw PickIssue.unreadable;
      }
      final bytes = convert
          ? await converter.jpeg(file)
          : await file.readAsBytes();
      if (bytes == null || bytes.isEmpty) throw PickIssue.unreadable;
      if (bytes.length > maxBytes) throw PickIssue.size;
      return bytes;
    }

    // Only one original is needed at a time. Keep a small preview in the draft.
    if (deferred && mime.startsWith('video/')) {
      return PickedFile(
        name: name,
        bytes: Uint8List(0),
        mime: mime,
        loadOriginal: original,
      );
    }
    if (deferred && _imageExtensions.containsKey(mime)) {
      Uint8List? thumbnail;
      try {
        thumbnail = await FlutterImageCompress.compressWithFile(
          file.path,
          minWidth: 384,
          minHeight: 384,
          quality: 84,
        );
      } catch (_) {
        // Some OS decoders cannot thumbnail all supported image formats.
      }
      if (thumbnail != null && thumbnail.isNotEmpty) {
        return PickedFile(
          name: name,
          bytes: thumbnail,
          mime: mime,
          loadOriginal: original,
        );
      }
    }
    return PickedFile(name: name, bytes: await original(), mime: mime);
  }
}

// Keep gallery metadata tied to the selected handle without retaining the file.
final galleryDurations = Expando<int>();
