import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'connect/connect_gate.dart';
import 'data/conversations.dart' show setConversationLocale;
import 'ui/home.dart';
import 'ui/library.dart';
import 'ui/style.dart';
import 'updates/surface.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
  final preferences = Appearance();
  await preferences.load();
  runApp(MainApp(preferences: preferences));
}

class MainApp extends StatelessWidget {
  const MainApp({super.key, required this.preferences});
  final Appearance preferences;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: preferences,
      builder: (context, _) => MaterialApp(
        debugShowCheckedModeBanner: false,
        title: 'Astrion Remote',
        theme: phoneTheme(Brightness.light),
        darkTheme: phoneTheme(Brightness.dark),
        themeMode: preferences.mode,
        locale: preferences.locale,
        supportedLocales: const [Locale('zh'), Locale('en')],
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        builder: (context, child) {
          setConversationLocale(Localizations.localeOf(context).languageCode);
          return Haptics(
            enabled: preferences.haptic,
            child: MediaQuery(
              data: MediaQuery.of(context).copyWith(
                disableAnimations:
                    preferences.reduced ||
                    MediaQuery.disableAnimationsOf(context),
              ),
              child: AnnotatedRegion<SystemUiOverlayStyle>(
                value:
                    (context.dark
                            ? SystemUiOverlayStyle.light
                            : SystemUiOverlayStyle.dark)
                        .copyWith(
                          statusBarColor: Colors.transparent,
                          systemNavigationBarColor: Colors.transparent,
                          systemNavigationBarContrastEnforced: false,
                        ),
                child: MediaPaging(
                  enabled: preferences.mediaPages,
                  child: child!,
                ),
              ),
            ),
          );
        },
        home: UpdateSurface(
          child: ConnectGate(
            builder: (context, remote, disconnect) => PhoneHome(
              key: ObjectKey(remote),
              remote: remote,
              disconnect: disconnect,
              preferences: preferences,
            ),
          ),
        ),
      ),
    );
  }
}
