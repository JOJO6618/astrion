import 'dart:io';
import 'dart:typed_data';
import 'package:astrion_mobile/network/media_stream.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'native range adapter seeks without reading skipped data and revokes access',
    () async {
      var current = true;
      final reads = <(int, int)>[];
      const size = 8 * 1024 * 1024;
      var version = 'v1';
      final source = await MediaStreamSource.open(
        (start, end) async {
          reads.add((start, end));
          return MediaSlice(
            Uint8List.fromList(
              List.generate(end - start + 1, (i) => (start + i) % 251),
            ),
            size,
            'video/mp4',
            version,
          );
        },
        () => current,
        'video/mp4',
      );
      final client = HttpClient()..findProxy = (_) => 'DIRECT';
      addTearDown(() async {
        client.close(force: true);
        await source.close();
      });
      Future<(int, String?, List<int>)> get(String range, {Uri? uri}) async {
        final request = await client.getUrl(uri ?? source.uri);
        request.headers.set('Range', range);
        final response = await request.close();
        return (
          response.statusCode,
          response.headers.value('content-range'),
          await response.expand((b) => b).toList(),
        );
      }

      expect(
        (await get('bytes=0-1', uri: source.uri.replace(path: '/other'))).$1,
        404,
      );
      expect(reads, isEmpty);
      final start = await get('bytes=0-1');
      expect(start.$1, 206);
      expect(start.$2, 'bytes 0-1/$size');
      expect(start.$3, [0, 1]);
      final tail = await get('bytes=-12');
      expect(tail.$3.length, 12);
      expect(reads.last, (size - 12, size - 1));
      final seek = await get('bytes=3000000-3600000');
      expect(seek.$3.length, 600001);
      expect(seek.$3.last, 3600000 % 251);
      expect(reads.length, 4);
      expect(reads[2].$1, 3000000);
      expect((await get('bytes=$size-')).$1, 416);
      version = 'v2';
      expect((await get('bytes=0-12')).$1, 502);
      current = false;
      expect((await get('bytes=0-1')).$1, 404);
      expect(reads.length, 5);
      await source.close();
      expect(get('bytes=0-1'), throwsA(isA<IOException>()));
    },
  );
}
