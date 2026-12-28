import 'dart:io';
import 'dart:typed_data';

import 'package:camera_platform_interface/camera_platform_interface.dart';
import 'package:flutter/widgets.dart';

/// No camera access. The viewfinder and saved PNG use the same solid color so
/// a flash or a gap during the real file decode is measurable in the recording.
class ProbeCamera extends CameraPlatform {
  ProbeCamera(this.bytes);
  final Uint8List bytes;

  @override
  Future<List<CameraDescription>> availableCameras() async => const [
    CameraDescription(
      name: 'test',
      lensDirection: CameraLensDirection.back,
      sensorOrientation: 90,
    ),
  ];

  @override
  Future<int> createCamera(
    CameraDescription description,
    ResolutionPreset? preset, {
    bool enableAudio = false,
  }) async => 1;

  @override
  Future<void> initializeCamera(
    int cameraId, {
    ImageFormatGroup imageFormatGroup = ImageFormatGroup.unknown,
  }) async {}

  @override
  Stream<CameraInitializedEvent> onCameraInitialized(int cameraId) =>
      Stream.value(
        CameraInitializedEvent(
          cameraId,
          1280,
          720,
          ExposureMode.auto,
          true,
          FocusMode.auto,
          true,
        ),
      );

  @override
  Stream<CameraErrorEvent> onCameraError(int cameraId) => const Stream.empty();

  @override
  Stream<DeviceOrientationChangedEvent> onDeviceOrientationChanged() =>
      const Stream.empty();

  @override
  Future<void> setFlashMode(int cameraId, FlashMode mode) async {}

  @override
  Widget buildPreview(int cameraId) =>
      const ColoredBox(color: Color(0xff244456));

  @override
  Future<XFile> takePicture(int cameraId) async {
    await Future<void>.delayed(const Duration(milliseconds: 220));
    final path =
        '${Directory.systemTemp.path}/handoff-${DateTime.now().microsecondsSinceEpoch}.png';
    await File(path).writeAsBytes(bytes);
    return _DelayedFile(path);
  }

  @override
  Future<void> dispose(int cameraId) async {}
}

class _DelayedFile extends XFile {
  _DelayedFile(super.path);

  @override
  Future<int> length() async {
    await Future<void>.delayed(const Duration(milliseconds: 580));
    return super.length();
  }
}
