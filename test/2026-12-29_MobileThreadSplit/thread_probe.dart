// iOS simulator only. Read thread identity from the Dart isolate itself.
import 'dart:ffi';
import 'dart:io';

import 'package:flutter/widgets.dart';

import '../2026-12-29_MobileModelLayers/probe.dart' as menu;

Future<void> main() async {
  final isMainThread = DynamicLibrary.process()
      .lookupFunction<Int32 Function(), int Function()>('pthread_main_np');
  final startup = isMainThread();
  final report = File('${Directory.systemTemp.path}/thread-split.txt');
  report.writeAsStringSync('starting\n');
  await menu.main();
  await WidgetsBinding.instance.endOfFrame;
  final frame = isMainThread();
  await Future<void>.delayed(const Duration(milliseconds: 500));
  report.writeAsStringSync('startup=$startup frame=$frame timer=${isMainThread()}\n');
}
