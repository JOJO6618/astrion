// The recorder only forwards platform messages for this synthetic UI test.
// Never log arguments, identifiers, text, or results from the messaging layer.
import 'dart:ui' as ui;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'entry_probe.dart' show entryProbe, menuEvents;

class _Messenger implements BinaryMessenger {
  _Messenger(this.parent);
  final BinaryMessenger parent;

  @override
  Future<ByteData?>? send(String channel, ByteData? message) =>
      parent.send(channel, message);

  @override
  Future<void> handlePlatformMessage(
    String channel,
    ByteData? data,
    ui.PlatformMessageResponseCallback? callback,
  ) => parent.handlePlatformMessage(channel, data, callback);

  @override
  void setMessageHandler(String channel, MessageHandler? handler) {
    if (channel != 'com.cyjai.astrion.mobile/menus' || handler == null) {
      parent.setMessageHandler(channel, handler);
      return;
    }
    parent.setMessageHandler(channel, (message) {
      if (message != null) {
        final op = const StandardMethodCodec().decodeMethodCall(message).method;
        if (const ['opened', 'closing', 'closed'].contains(op)) {
          menuEvents.add('$op=${DateTime.now().microsecondsSinceEpoch}');
        }
      }
      return handler(message);
    });
  }
}

class _Binding extends WidgetsFlutterBinding {
  @override
  BinaryMessenger createBinaryMessenger() =>
      _Messenger(super.createBinaryMessenger());
}

Future<void> main() async {
  _Binding();
  await entryProbe(interactive: true);
}
