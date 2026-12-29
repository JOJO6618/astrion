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
  PeakPainter(this.peaks, this.fraction, this.color);
  final List<double> peaks;
  final double fraction;
  final Color color;
  @override
  void paint(Canvas canvas, Size size) {
    if (peaks.isEmpty || size.width < 8) return;
    final count = math.min(peaks.length, (size.width / 3).floor());
    final paint = Paint()
      ..strokeWidth = 2
      ..strokeCap = StrokeCap.round;
    for (var i = 0; i < count; i++) {
      final x = size.width * (i + .5) / count;
      final h = math.max(1.0, peaks[i * peaks.length ~/ count] * 12);
      paint.color = color.withValues(alpha: i / count < fraction ? 1 : .28);
      canvas.drawLine(
        Offset(x, size.height / 2 - h),
        Offset(x, size.height / 2 + h),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(PeakPainter oldDelegate) =>
      peaks != oldDelegate.peaks ||
      fraction != oldDelegate.fraction ||
      color != oldDelegate.color;
}
