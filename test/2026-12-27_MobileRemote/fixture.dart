import 'dart:io';

import 'package:astrion_mobile/network/remote.dart';

String? saved;
RemoteSession session = RemoteSession(
  persist: (data) async {
    saved = data;
  },
);
String get relay => Platform.environment['MOBILE_TEST_RELAY']!;
String get password => Platform.environment['MOBILE_TEST_PASSWORD']!;

void check(bool value, String label) {
  if (!value) throw StateError(label);
}

Future<Remote> connectFixture() async {
  SecurityContext.defaultContext.setTrustedCertificates(
    Platform.environment['MOBILE_TEST_CA']!,
  );
  final host = RemoteSession();
  try {
    await host.connect(Platform.environment['MOBILE_TEST_HOST']!);
    check(host.step == ConnectStep.hostPassword, 'HTTPS Host needs password');
    await host.hostLogin(password);
    final direct = host.current!;
    check(
      (await direct.get('/api/session-status'))['logged_in'] == true,
      'direct Host session',
    );
    await session.connect(relay);
    check(session.step == ConnectStep.account, 'relay manifest');
    await session.signIn(
      'mobile-test',
      password,
      invite: Platform.environment['MOBILE_TEST_INVITE'],
    );
    check(
      session.devices.isEmpty && session.account == 'mobile-test',
      'new Relay account',
    );
    final code = await session.enroll();
    final result = await direct.post('/api/remote/device/pair', {
      'relay': relay,
      'name': 'Mobile Mac',
      'code': code,
    });
    check(result['success'] == true, 'pair');
    await session.refresh();
    final device = session.devices.single;
    check(
      !device.approved &&
          device.name == 'Mobile Mac' &&
          device.fingerprint == result['device']['fingerprint'],
      'verify full device fingerprint',
    );
    await session.approve(device);
    for (int i = 0; i < 60 && !session.devices.single.available; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 500));
      await session.refresh();
    }
    check(session.devices.single.available, 'host heartbeat');
    await session.open(session.devices.single);
    check(
      session.step == ConnectStep.hostPassword,
      'paired session independent of direct Host',
    );
    await session.hostLogin(password);
    await session.saved;
    check(
      saved != null && !saved!.contains(password) && !saved!.contains(code),
      'no password or enrollment saved',
    );
    await host.logout();
    return session.current!;
  } finally {
    host.dispose();
  }
}

Future<void> closeFixture() async {
  try {
    await session.logout();
  } finally {
    session.dispose();
  }
}
