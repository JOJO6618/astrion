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
  mixedMedia,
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
    return imagesOnly
        ? picker.pickMultiImage(limit: count, requestFullMetadata: false)
        : picker.pickMultipleMedia(limit: count, requestFullMetadata: false);
  }

  Future<List<XFile>> documents(int count) async {
    // A Files picker can also browse image/video files in cloud providers.
    // FileType.media would reopen Photos on iOS instead.
    final result = await FilePicker.platform.pickFiles(
      allowMultiple: count > 1,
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
    this.separateMedia = false,
    required this.source,
  });

  final int remaining;
  final int perFileLimit;
  final bool imagesOnly;
  final bool mediaOnly;
  final List<PickedFile> existing;
  final bool separateMedia;
  final AttachmentSource source;

  Future<List<PickedFile>> readSelection(
    List<XFile> selected,
    bool Function() current,
  ) async {
    if (selected.length > remaining) throw PickIssue.count;
    final files = <PickedFile>[];
    for (final file in selected) {
      if (!current()) return const [];
      files.add(await read(file));
      final issue = mediaIssue(
        images: files.where((f) => f.image).length,
        videos: files.where((f) => f.video).length,
      );
      if (issue != null) throw issue;
    }
    return files;
  }

  // Reflect the sender's limits while the user can still adjust their selection.
  // Recents provide their type without downloading iCloud originals.
  PickIssue? mediaIssue({required int images, required int videos}) {
    final totalVideos = videos + existing.where((file) => file.video).length;
    if (totalVideos > 1) return PickIssue.videoCount;
    if (separateMedia &&
        totalVideos > 0 &&
        (images > 0 || existing.any((file) => file.image))) {
      return PickIssue.mixedMedia;
    }
    return null;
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
    Uint8List bytes;
    if (convert) {
      final jpg = await source.jpeg(file);
      if (jpg == null || jpg.isEmpty) throw PickIssue.format;
      bytes = jpg;
      mime = 'image/jpeg';
    } else {
      if (big) throw PickIssue.size;
      if ((imagesOnly || mediaOnly) &&
          !_imageExtensions.containsKey(mime) &&
          (imagesOnly || !_videos.contains(mime))) {
        throw PickIssue.format;
      }
      bytes = await file.readAsBytes();
    }
    if (bytes.isEmpty) throw PickIssue.unreadable;
    if (bytes.length > perFileLimit) throw PickIssue.size;
    return PickedFile(
      name: _name(file.name, _imageExtensions[mime]),
      bytes: bytes,
      mime: mime,
    );
  }
}

// Keep gallery metadata tied to the selected handle without retaining the file.
final galleryDurations = Expando<int>();
