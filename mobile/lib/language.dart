// This file stays Dart-only. The connection client also runs in isolates
// and in the standalone HTTPS integration test without Flutter bindings.
String? _language;
String? get selectedLanguage => _language;

/// Set at the MaterialApp boundary after resolving system or explicit locale.
void setConversationLocale(String? code) {
  _language = code?.toLowerCase().split(RegExp('[-_]')).first;
}
