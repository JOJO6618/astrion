// Simulator-only experiment. Acknowledge the first laid-out frame, not a timer.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../2026-12-28_MobileSheetEntry/entry_probe.dart' show menuEvents;
import 'probe.dart' as probe;

Future<void> main() async {
  await probe.main();
  const channel = MethodChannel('com.cyjai.astrion.mobile/firstFrameExperiment');
  channel.setMethodCallHandler((call) async {
    if (call.method != 'selected') throw MissingPluginException();
    menuEvents.add('selected=${call.arguments}');
    await WidgetsBinding.instance.endOfFrame;
    menuEvents.add('laidout=${DateTime.now().microsecondsSinceEpoch}');
    return true;
  });
}
