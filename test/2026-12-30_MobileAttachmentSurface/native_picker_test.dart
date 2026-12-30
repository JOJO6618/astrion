import 'dart:async';

import 'package:astrion_mobile/attachments/flight.dart';
import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/attachments/native_picker.dart';
import 'package:astrion_mobile/attachments/picker.dart';
import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:cross_file/cross_file.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const presenter = MethodChannel('com.cyjai.astrion.mobile/attachments');
const codec = StandardMethodCodec();
const anchor = Rect.fromLTWH(22, 690, 44, 44);

class _Policy extends AttachmentPolicy {
  _Policy()
    : super(
        remaining: 2,
        perFileLimit: 1024,
        imagesOnly: false,
        mediaOnly: false,
        source: const AttachmentSource(),
      );
  final reads = <String>[];
  Completer<void>? paused;
  @override
  Future<PickedFile> read(XFile file) async {
    reads.add(file.name);
    if (paused != null) await paused!.future;
    if (file.name == 'broken') throw PickIssue.unreadable;
    return PickedFile(
      name: file.name,
      bytes: Uint8List.fromList([1]),
      mime: 'image/png',
    );
  }
}

class _Bridge {
  final closed = Completer<void>();
  final picker = NativeAttachmentPicker();
  final policy = _Policy();
  final events = <MethodCall>[];
  late BuildContext context;
  late MethodChannel transaction;
  late final TestDefaultBinaryMessenger messenger;
  late Map options;
  AttachmentFlight? flight;
  final tiles = ValueNotifier<Widget>(const SizedBox.expand());

  Future<void> mount(WidgetTester tester) async {
    messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(presenter, (call) async {
      expect(call.method, 'open');
      options = call.arguments as Map;
      transaction = MethodChannel('${presenter.name}/${options['id']}');
      messenger.setMockMethodCallHandler(transaction, (event) async {
        events.add(event);
        return null;
      });
      await closed.future;
      return null;
    });
    addTearDown(() {
      picker.cancel();
      if (!closed.isCompleted) closed.complete();
      messenger.setMockMethodCallHandler(presenter, null);
      messenger.setMockMethodCallHandler(transaction, null);
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: phoneTheme(Brightness.light),
        home: Builder(
          builder: (ctx) {
            context = ctx;
            return ValueListenableBuilder<Widget>(
              valueListenable: tiles,
              builder: (_, child, _) => child,
            );
          },
        ),
      ),
    );
  }

  Future<List<PickedFile>> pick() => picker.pick(
    context,
    policy: policy,
    anchor: anchor,
    onFlight: (f) => flight = f,
  );

  Future<Object?> send(String method, [Object? payload]) async {
    final response = Completer<Object?>();
    await messenger.handlePlatformMessage(
      transaction.name,
      codec.encodeMethodCall(MethodCall(method, payload)),
      (data) {
        response.complete(data == null ? null : codec.decodeEnvelope(data));
      },
    );
    return response.future;
  }

  Future<Object?> prepare(int ticket, List<String> names) => send('prepare', {
    'ticket': ticket,
    'files': [
      for (final name in names) {'path': '/simulator/$name'},
    ],
  });
}

void main() {
  testWidgets(
    'native entry never pushes a Flutter picker, cancellation returns no files',
    (t) async {
      final bridge = _Bridge();
      await bridge.mount(t);
      final result = pickAttachments(
        bridge.context,
        nativePicker: bridge.picker,
        remaining: 3,
        anchor: anchor,
      );
      await t.pump();
      expect(bridge.options['anchor'], [22, 690, 44, 44]);
      expect(bridge.options['limit'], 3);
      expect(find.byKey(const ValueKey('attachment-surface')), findsNothing);
      expect(await bridge.pick(), isEmpty);
      bridge.closed.complete();
      expect(await result, isEmpty);
    },
  );

  testWidgets(
    'validate selection, retry after failure, preserve order and deliver once',
    (t) async {
      final bridge = _Bridge();
      await bridge.mount(t);
      final result = bridge.pick();
      await t.pump();
      expect(
        await bridge.send('check', {'images': 3, 'videos': 0}),
        isNotEmpty,
      );
      expect(await bridge.send('check', {'images': 1, 'videos': 0}), '');
      expect(await bridge.prepare(1, ['broken']), isNotEmpty);
      expect(await bridge.prepare(2, ['b.png', 'a.png']), '');
      expect(
        await bridge.send('commit', {'ticket': 1, 'animate': true}),
        false,
      );
      expect(await bridge.send('commit', {'ticket': 2, 'animate': true}), true);
      final files = await result;
      expect(files.map((f) => f.name), ['b.png', 'a.png']);
      expect(
        await bridge.send('commit', {'ticket': 2, 'animate': true}),
        false,
      );
      final flight = bridge.flight!;
      expect(
        flight.target(files.first),
        isNot(same(flight.target(files.last))),
      );
      bridge.tiles.value = Row(
        children: [
          for (final file in files)
            SizedBox.square(key: flight.target(file), dimension: 71),
        ],
      );
      await t.pump();
      expect(bridge.events.any((e) => e.method == 'targets'), isTrue);
      final ack = bridge.send('landed');
      await t.pump();
      await ack;
      await flight.finished;
      bridge.closed.complete();
    },
  );

  testWidgets(
    'navigation during an import prevents delivery to another conversation',
    (t) async {
      final bridge = _Bridge();
      await bridge.mount(t);
      final result = bridge.pick();
      await t.pump();
      bridge.policy.paused = Completer<void>();
      final pending = bridge.prepare(7, ['old.png', 'later.png']);
      await t.pump();
      bridge.picker.cancel();
      bridge.policy.paused!.complete();
      await t.pump();
      expect(await pending, false);
      expect(await result, isEmpty);
      expect(bridge.policy.reads, ['old.png']);
      expect(bridge.events.last.method, 'cancel');
      expect(bridge.flight, isNull);
      bridge.closed.complete();
    },
  );
}
