import 'dart:io';
import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'package:just_waveform/just_waveform.dart';
import 'package:path_provider/path_provider.dart';

/// Waveform extraction is optional, independent from playback and bounded even
/// for a server that ignores Range. Never keep a second large audio download.
Future<List<double>> audioPeaks(Uri uri, bool Function() current) async {
  const limit = 8 * 1024 * 1024;
  final client = HttpClient()..connectionTimeout = const Duration(seconds: 8);
  Directory? dir;
  try {
    final request = await client.getUrl(uri);
    request.followRedirects = false;
    final response = await request.close().timeout(const Duration(seconds: 12));
    if (response.statusCode != 200 ||
        response.contentLength <= 0 ||
        response.contentLength > limit ||
        !current()) {
      return [];
    }
    final ext = switch (response.headers.contentType?.mimeType) {
      'audio/mp4' || 'audio/x-m4a' => 'm4a',
      'audio/aac' => 'aac',
      'audio/wav' || 'audio/x-wav' => 'wav',
      'audio/ogg' => 'ogg',
      'audio/flac' => 'flac',
      'audio/mpeg' => 'mp3',
      _ => null,
    };
    if (ext == null) return [];
    dir = await (await getTemporaryDirectory()).createTemp('astrion-audio-');
    final file = File('${dir.path}/preview.$ext');
    final out = await file.open(mode: FileMode.writeOnly);
    var length = 0;
    try {
      await for (final bytes in response.timeout(const Duration(seconds: 10))) {
        length += bytes.length;
        if (!current() || length > limit) return [];
        await out.writeFrom(bytes);
      }
    } finally {
      await out.close();
    }
    if (!current() || length != response.contentLength) return [];
    final result =
        await JustWaveform.extract(
              audioInFile: file,
              waveOutFile: File('${dir.path}/wave.dat'),
              zoom: const WaveformZoom.pixelsPerSecond(24),
            )
            .firstWhere((p) => p.waveform != null)
            .timeout(const Duration(seconds: 30));
    final wave = result.waveform!;
    final peaks = List.generate(72, (i) {
      var peak = 0;
      for (
        var n = i * wave.length ~/ 72;
        n < (i + 1) * wave.length ~/ 72;
        n++
      ) {
        peak = math.max(
          peak,
          math.max(wave.getPixelMin(n).abs(), wave.getPixelMax(n).abs()),
        );
      }
      return peak;
    });
    final max = math.max(1, peaks.reduce(math.max));
    return peaks.map((p) => math.sqrt(p / max)).toList();
  } catch (_) {
    return [];
  } finally {
    client.close(force: true);
    try {
      await dir?.delete(recursive: true);
    } on FileSystemException {
      /* Already reclaimed. */
    }
  }
}

class PeakPainter extends CustomPainter {
  PeakPainter(this.peaks, this.fraction, this.color) : super(repaint: fraction);
  final List<double> peaks;
  final ValueNotifier<double> fraction;
  final Color color;
  final _wave = Path();
  Size? _waveSize;

  void _shape(Size size) {
    if (_waveSize == size) return;
    _waveSize = size;
    _wave.reset();
    final count = math.min(peaks.length, (size.width / 3.35).floor());
    for (var i = 0; i < count; i++) {
      final x = size.width * (i + .5) / count;
      final h = math.max(1.0, peaks[i * peaks.length ~/ count] * 11.5);
      _wave.moveTo(x, size.height / 2 - h);
      _wave.lineTo(x, size.height / 2 + h);
    }
  }

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width < 8) return;
    final x = size.width * fraction.value;
    final y = size.height / 2;
    final paint = Paint()
      ..color = color.withValues(alpha: .23)
      ..strokeCap = StrokeCap.round;
    if (peaks.isEmpty) {
      paint.strokeWidth = 3;
      canvas.drawLine(Offset(0, y), Offset(size.width, y), paint);
      paint.color = color;
      canvas.drawLine(Offset(0, y), Offset(x, y), paint);
      canvas.drawCircle(Offset(x, y), 4.5, paint);
      return;
    }
    _shape(size);
    paint
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    canvas.drawPath(_wave, paint);
    paint.color = color;
    canvas.save();
    canvas.clipRect(Rect.fromLTWH(0, 0, x, size.height));
    canvas.drawPath(_wave, paint);
    canvas.restore();
    paint.strokeWidth = 1.6;
    canvas.drawLine(Offset(x, y - 12), Offset(x, y + 12), paint);
  }

  @override
  bool shouldRepaint(PeakPainter oldDelegate) =>
      peaks != oldDelegate.peaks ||
      fraction != oldDelegate.fraction ||
      color != oldDelegate.color;
}
