import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import '../ui/style.dart';
import 'app_icons.dart';

Future<void> showAppIconPicker(BuildContext context) async {
  await panel<void>(
    context,
    context.tr('应用图标', 'App icon'),
    (_) => const AppIconPicker(),
    maxHeight: .92,
  );
}

class AppIconPicker extends StatefulWidget {
  const AppIconPicker({super.key});

  @override
  State<AppIconPicker> createState() => _AppIconPickerState();
}

class _AppIconPickerState extends State<AppIconPicker> {
  AppIconChoice? current;
  AppIconChoice draft = AppIconChoice.primary;
  bool loading = true, busy = false;
  String? problem;

  @override
  void initState() {
    super.initState();
    _read();
  }

  Future<void> _read() async {
    if (!loading) setState(() => loading = true);
    try {
      final installed = await DeviceIcons.read();
      if (mounted) setState(() => current = draft = installed);
    } catch (_) {
      // Keep the picker in a retryable state. Don't invent an installed icon.
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  void _select(AppIconChoice choice) {
    if (busy) return;
    setState(() {
      draft = choice;
      problem = null;
    });
  }

  Future<void> _apply() async {
    if (busy || current == null || current!.id == draft.id) return;
    setState(() {
      busy = true;
      problem = null;
    });
    try {
      final installed = await DeviceIcons.apply(draft);
      if (!mounted) return;
      setState(() => current = installed);
      if (ModalRoute.of(context)?.isCurrent == true) Navigator.pop(context);
    } catch (error) {
      if (!mounted) return;
      setState(() {
        problem = error is PlatformException && error.code == 'unsupported'
            ? context.tr(
                '此设备不支持更换应用图标。',
                'This device does not support alternate icons.',
              )
            : context.tr(
                '图标更换失败，请重试。',
                'Could not change the icon. Please try again.',
              );
      });
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Widget _title(String name, String value) => Padding(
    padding: const EdgeInsets.fromLTRB(6, 13, 6, 5),
    child: Row(
      children: [
        Text(
          name,
          style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: Text(
            value,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            textAlign: TextAlign.right,
            style: TextStyle(fontSize: 14, color: context.secondary),
          ),
        ),
      ],
    ),
  );

  Widget _choices<T>(List<T> items, int columns, Widget Function(T) item) =>
      Column(
        children: [
          for (var i = 0; i < items.length; i += columns)
            Row(
              children: [
                for (final value in items.skip(i).take(columns))
                  Expanded(child: item(value)),
              ],
            ),
        ],
      );

  Widget _option({
    required String label,
    required bool selected,
    required Widget art,
    required VoidCallback choose,
    bool round = false,
  }) {
    final border = Border.all(
      color: selected ? context.ink : Colors.transparent,
      width: 2,
    );
    return Tap(
      label: label,
      selected: selected,
      haptic: !selected,
      onTap: busy ? null : choose,
      child: SizedBox(
        height: round ? 49 : 64,
        child: Center(
          child: AnimatedContainer(
            duration: context.motion(quick),
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(
              shape: round ? BoxShape.circle : BoxShape.rectangle,
              borderRadius: round ? null : BorderRadius.circular(16),
              border: border,
            ),
            child: art,
          ),
        ),
      ),
    );
  }

  Widget _swatch(int top, int bottom) => Container(
    width: 32,
    height: 32,
    decoration: BoxDecoration(
      shape: BoxShape.circle,
      gradient: LinearGradient(
        begin: const Alignment(-.4, -1),
        end: const Alignment(.4, 1),
        colors: [Color(top), Color(bottom)],
      ),
      border: Border.all(color: context.ink.withValues(alpha: .10), width: .7),
    ),
  );

  @override
  Widget build(BuildContext context) {
    if (loading) {
      return const SizedBox(height: 180, child: Center(child: WaitPulse()));
    }
    if (current == null) {
      return Padding(
        padding: const EdgeInsets.all(28),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(context.tr('无法读取当前图标。', 'Unable to read the current icon.')),
            Tap(
              onTap: _read,
              child: Padding(
                padding: const EdgeInsets.all(14),
                child: Text(
                  context.tr('重试', 'Retry'),
                  style: TextStyle(color: context.tint),
                ),
              ),
            ),
          ],
        ),
      );
    }
    final changed = current!.id != draft.id;
    final pose = draft.pose, tint = draft.tint, back = draft.background;
    final previewSize = (MediaQuery.sizeOf(context).height * .145).clamp(
      80.0,
      126.0,
    );
    return AnimatedSize(
      duration: context.motion(const Duration(milliseconds: 240)),
      curve: settle,
      alignment: Alignment.topCenter,
      child: SingleChildScrollView(
        padding: EdgeInsets.fromLTRB(
          20,
          0,
          20,
          7 + MediaQuery.paddingOf(context).bottom,
        ),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 416),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 6),
                  child: IconArtwork(draft, previewSize),
                ),
                _title(context.tr('形象', 'Style'), context.tr(pose.zh, pose.en)),
                _choices(
                  IconPose.values,
                  4,
                  (item) => _option(
                    label: context.tr(item.zh, item.en),
                    selected: pose == item,
                    art: IconArtwork(draft.withOptions(pose: item), 46),
                    choose: () => _select(draft.withOptions(pose: item)),
                  ),
                ),
                if (pose != IconPose.original) ...[
                  _title(
                    context.tr('形象颜色', 'Asta color'),
                    context.tr(tint.zh, tint.en),
                  ),
                  _choices(
                    AstaTint.values,
                    6,
                    (item) => _option(
                      label: context.tr(item.zh, item.en),
                      selected: tint == item,
                      round: true,
                      art: _swatch(item.rgb, item.rgb),
                      choose: () => _select(draft.withOptions(tint: item)),
                    ),
                  ),
                ],
                if (pose.backdrop) ...[
                  _title(
                    context.tr('背景颜色', 'Background'),
                    context.tr(back.zh, back.en),
                  ),
                  _choices(
                    IconBackdrop.values,
                    6,
                    (item) => _option(
                      label: context.tr(item.zh, item.en),
                      selected: back == item,
                      round: true,
                      art: _swatch(item.top, item.bottom),
                      choose: () =>
                          _select(draft.withOptions(background: item)),
                    ),
                  ),
                ],
                if (problem != null)
                  Padding(
                    padding: const EdgeInsets.only(top: 12),
                    child: Text(
                      problem!,
                      style: TextStyle(color: context.danger),
                    ),
                  ),
                Padding(
                  padding: const EdgeInsets.only(top: 18),
                  child: Row(
                    children: [
                      Expanded(
                        flex: 2,
                        child: _action(
                          context.tr('恢复默认', 'Reset'),
                          draft.id == AppIconChoice.primary.id || busy
                              ? null
                              : () => _select(AppIconChoice.primary),
                        ),
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        flex: 3,
                        child: _action(
                          changed
                              ? context.tr('应用图标', 'Apply icon')
                              : context.tr('已应用', 'In use'),
                          busy || !changed ? null : _apply,
                          primary: true,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _action(String text, VoidCallback? action, {bool primary = false}) =>
      Tap(
        onTap: action,
        scale: .97,
        child: Container(
          alignment: Alignment.center,
          height: 50,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          decoration: BoxDecoration(
            color: primary ? context.ink : context.wash,
            borderRadius: BorderRadius.circular(25),
          ),
          child: busy && primary
              ? SizedBox.square(
                  dimension: 18,
                  child: CircularProgressIndicator(
                    color: context.paper,
                    strokeWidth: 2,
                  ),
                )
              : FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(
                    text,
                    maxLines: 1,
                    style: TextStyle(
                      color: primary ? context.paper : context.ink,
                      fontSize: 16,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ),
        ),
      );
}
