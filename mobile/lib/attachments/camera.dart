import 'dart:async';
import 'dart:io';

import 'package:camera/camera.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/services.dart';

import '../ui/style.dart';
import 'controls.dart';
import 'flight.dart';
import 'media.dart';

class CameraPane extends StatefulWidget {
  const CameraPane({
    super.key,
    required this.source,
    required this.loading,
    required this.back,
    required this.attach,
    required this.error,
  });

  final AttachmentSource source;
  final bool loading;
  final VoidCallback back;
  final ImportMedia attach;
  final ValueChanged<Object> error;

  @override
  State<CameraPane> createState() => _CameraPaneState();
}

class _CameraPaneState extends State<CameraPane> with WidgetsBindingObserver {
  CameraController? _camera;
  List<CameraDescription> _lenses = const [];
  CameraLensDirection _direction = CameraLensDirection.back;
  Object? _failure;
  ({XFile file, ImageProvider image})? _shot;
  final _viewfinder = GlobalKey();
  int _session = 0;
  bool _resume = false, _options = false, _capturing = false, _flash = false;

  // Opening, shooting, flipping and releasing share one native camera. In
  // particular, the permission sheet can suspend the app during initialize().
  static Future<void>? _hardware;

  static void _enqueue(Future<void> Function() operation) {
    final pending = (_hardware ?? Future<void>.value()).then(
      (_) => operation(),
    );
    _hardware = pending;
    pending.whenComplete(() {
      if (_hardware == pending) _hardware = null;
    });
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _restart();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _release();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed && _resume) {
      _resume = false;
      _restart();
    } else if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.detached ||
        (state == AppLifecycleState.inactive && _camera != null)) {
      _resume = _shot == null;
      setState(_release);
    }
  }

  Future<void> _disposeCamera(CameraController? camera) async {
    try {
      await camera?.dispose();
    } on CameraException {
      // A disconnected camera can already have been released by the OS.
    } on PlatformException {
      // The activity or surface was torn down before dispose completed.
    }
  }

  void _release() {
    _session++;
    final old = _camera;
    _camera = null;
    _capturing = false;
    _options = false;
    _flash = false;
    if (old != null) _enqueue(() => _disposeCamera(old));
  }

  void _restart() {
    setState(() {
      _release();
      _failure = null;
      _shot = null;
    });
    final ticket = _session;
    bool current() => mounted && ticket == _session;
    _enqueue(() async {
      if (!current()) return;
      CameraController? opening;
      try {
        final lenses = await availableCameras();
        if (!current()) return;
        if (lenses.isEmpty) throw CameraException('Unavailable', null);
        final lens = lenses.firstWhere(
          (c) => c.lensDirection == _direction,
          orElse: () => lenses.first,
        );
        opening = CameraController(
          lens,
          ResolutionPreset.veryHigh,
          enableAudio: false,
        );
        await opening.initialize();
        if (!current()) {
          await _disposeCamera(opening);
          return;
        }
        // Some cameras default to auto flash. Never surprise the user.
        try {
          await opening.setFlashMode(FlashMode.off);
        } on CameraException {
          // Front cameras commonly lack a flash.
        }
        if (!current()) {
          await _disposeCamera(opening);
          return;
        }
        setState(() {
          _camera = opening;
          _lenses = lenses;
          _direction = lens.lensDirection;
        });
      } catch (error) {
        await _disposeCamera(opening);
        if (current()) setState(() => _failure = error);
      }
    });
  }

  void _flip() {
    _direction = _direction == CameraLensDirection.front
        ? CameraLensDirection.back
        : CameraLensDirection.front;
    _restart();
  }

  void _toggleFlash() {
    final camera = _camera;
    if (camera == null) return;
    final on = !_flash;
    setState(() => _options = false);
    _enqueue(() async {
      if (_camera != camera) return;
      try {
        await camera.setFlashMode(on ? FlashMode.always : FlashMode.off);
        if (_camera == camera) setState(() => _flash = on);
      } catch (_) {
        if (_camera == camera) widget.error(PickIssue.flash);
      }
    });
  }

  void _take() {
    final camera = _camera;
    if (camera == null || _capturing) return;
    if (context.vibrates) HapticFeedback.mediumImpact();
    setState(() {
      _capturing = true;
      _options = false;
    });
    _enqueue(() async {
      if (_camera != camera) return;
      try {
        final shot = await camera.takePicture();
        if (_camera != camera) return;
        // Decoding must not keep the hardware queue locked on cancellation.
        unawaited(_prepareShot(camera, shot));
      } catch (_) {
        if (_camera == camera) {
          setState(() => _capturing = false);
          widget.error(PickIssue.capture);
        }
      }
    });
  }

  Future<void> _prepareShot(CameraController camera, XFile shot) async {
    // Keep the viewfinder painted until the first still frame can replace it.
    // Reuse this exact provider for confirmation and the flight.
    final image = ResizeImage(FileImage(File(shot.path)), width: 1100);
    Object? failure;
    try {
      await precacheImage(
        image,
        context,
        onError: (error, _) => failure = error,
      );
    } catch (error) {
      failure = error;
    }
    if (!mounted || _camera != camera) return;
    if (failure != null) {
      setState(() => _capturing = false);
      widget.error(PickIssue.capture);
      return;
    }
    setState(() {
      _shot = (file: shot, image: image);
      _release();
    });
  }

  Future<void> _settings() async {
    try {
      _resume = true;
      await widget.source.settings();
    } catch (_) {
      if (mounted) widget.error(PickIssue.capture);
    }
  }

  Widget _error(Object error) {
    final denied = error is CameraException && error.code.contains('Access');
    return TrayFallback(
      icon: CupertinoIcons.camera,
      caption: denied
          ? context.tr('请在设置中允许使用相机', 'Allow camera access in Settings')
          : context.tr('无法打开相机', 'Camera unavailable'),
      actions: {
        if (denied) context.tr('打开设置', 'Open Settings'): _settings,
        context.tr('重试', 'Try again'): _restart,
        if (!denied)
          context.tr('系统相机', 'System camera'): () {
            widget.attach(() async {
              final file = await widget.source.systemCamera();
              return [if (file != null) file];
            });
          },
      },
    );
  }

  Widget _preview(CameraController controller) {
    final value = controller.value;
    if (value.hasError) return _error(value.errorDescription!);
    final size = value.previewSize!;
    final portrait =
        value.deviceOrientation == DeviceOrientation.portraitUp ||
        value.deviceOrientation == DeviceOrientation.portraitDown;
    return FittedBox(
      fit: BoxFit.cover,
      clipBehavior: Clip.hardEdge,
      child: SizedBox(
        width: portrait ? size.height : size.width,
        height: portrait ? size.width : size.height,
        child: CameraPreview(controller),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final camera = _camera;
    if (camera == null) return _body(context, null);
    // A runtime camera disconnect removes the shutter as well as the preview.
    return ValueListenableBuilder(
      valueListenable: camera,
      builder: (context, _, _) => _body(context, camera),
    );
  }

  Widget _body(BuildContext context, CameraController? camera) {
    final shot = _shot;
    final failure = _failure;
    final inset = MediaQuery.viewPaddingOf(context).bottom;
    final active = camera != null && !camera.value.hasError;
    return Stack(
      fit: StackFit.expand,
      children: [
        if (shot != null)
          Image(
            image: shot.image,
            key: _viewfinder,
            fit: BoxFit.cover,
            errorBuilder: (_, error, _) => _error(error),
          )
        else if (failure != null)
          _error(failure)
        else if (camera != null)
          _preview(camera)
        else
          Center(child: WaitPulse(color: context.ink)),
        Positioned(
          left: 20,
          right: 20,
          bottom: inset > 31 ? inset - 22 : 12,
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              LensButton(
                label: shot != null
                    ? context.tr('重拍', 'Retake')
                    : context.tr('返回', 'Back'),
                icon: shot != null
                    ? CupertinoIcons.arrow_counterclockwise
                    : CupertinoIcons.chevron_left,
                onTap: shot != null ? _restart : widget.back,
              ),
              if (shot != null)
                LensButton(
                  label: context.tr('使用照片', 'Use photo'),
                  icon: CupertinoIcons.checkmark,
                  primary: true,
                  loading: widget.loading,
                  onTap: () => widget.attach(
                    () async => [shot.file],
                    sources: [_viewfinder],
                  ),
                )
              else if (active) ...[
                Transform.translate(
                  offset: const Offset(0, -2),
                  child: Tap(
                    label: context.tr('拍照', 'Take photo'),
                    onTap: _capturing ? null : _take,
                    scale: .88,
                    child: Container(
                      width: 61,
                      height: 61,
                      padding: const EdgeInsets.all(5.25),
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        border: Border.all(
                          width: 1,
                          color: CupertinoColors.white.withValues(alpha: .35),
                        ),
                        boxShadow: [
                          BoxShadow(
                            color: CupertinoColors.black.withValues(alpha: .20),
                            blurRadius: 10,
                          ),
                        ],
                      ),
                      child: AnimatedScale(
                        scale: _capturing ? .82 : 1,
                        duration: context.motion(quick),
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            color: CupertinoColors.white.withValues(alpha: .91),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
                LensButton(
                  label: context.tr('相机选项', 'Camera options'),
                  icon: _options
                      ? CupertinoIcons.xmark
                      : _flash
                      ? CupertinoIcons.bolt_fill
                      : CupertinoIcons.ellipsis,
                  onTap: _capturing
                      ? null
                      : () => setState(() => _options = !_options),
                ),
              ],
            ],
          ),
        ),
        if (active)
          Positioned(
            bottom: (inset > 31 ? inset - 21 : 12) + 67,
            right: 20,
            child: IgnorePointer(
              ignoring: !_options,
              child: AnimatedScale(
                scale: _options ? 1 : 0,
                alignment: Alignment.bottomCenter,
                duration: context.motion(quick),
                curve: settle,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (_lenses.any((lens) => lens.lensDirection != _direction))
                      LensButton(
                        label: context.tr('翻转相机', 'Flip camera'),
                        icon: CupertinoIcons.camera_rotate,
                        onTap: _flip,
                      ),
                    LensButton(
                      label: _flash
                          ? context.tr('关闭闪光灯', 'Turn flash off')
                          : context.tr('打开闪光灯', 'Turn flash on'),
                      icon: _flash
                          ? CupertinoIcons.bolt_fill
                          : CupertinoIcons.bolt_slash,
                      onTap: _toggleFlash,
                    ),
                  ],
                ),
              ),
            ),
          ),
      ],
    );
  }
}
