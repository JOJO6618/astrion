part of '../ui/library.dart';

typedef _Record = Map<String, dynamic>;

// The old page's native top and bottom bars would split the incoming Flutter
// page into platform overlays. Keep their state but paint the Flutter fallbacks
// while covered, including during an interactive Cupertino back swipe.
class _SettingsRoute<T> extends CupertinoPageRoute<T> {
  _SettingsRoute({required super.builder}) : super(allowSnapshotting: false);

  @override
  DelegatedTransitionBuilder get delegatedTransition => _cover;

  Widget _cover(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondary,
    bool allowSnapshotting,
    Widget? child,
  ) => MaterialCapture(active: true, child: child!);
}

Future<T?> _openSettings<T>(BuildContext context, WidgetBuilder build) {
  final duration = context.motion(const Duration(milliseconds: 190));
  return Navigator.of(context).push<T>(
    !context.still && Theme.of(context).platform == TargetPlatform.iOS
        ? _SettingsRoute<T>(builder: build)
        : PageRouteBuilder<T>(
            pageBuilder: (c, _, _) => build(c),
            transitionDuration: duration,
            reverseTransitionDuration: duration,
            transitionsBuilder: (c, animation, _, page) {
              final curved = animation.drive(CurveTween(curve: settle));
              return FadeTransition(
                opacity: curved,
                child: SlideTransition(
                  position: Tween(
                    begin: const Offset(.06, 0),
                    end: Offset.zero,
                  ).animate(curved),
                  child: page,
                ),
              );
            },
          ),
  );
}

class _SettingsFrame extends StatelessWidget {
  const _SettingsFrame({
    required this.title,
    required this.body,
    this.root = false,
    this.trailing,
    this.busy = false,
  });
  final String title;
  final Widget body;
  final Widget? trailing;
  final bool root, busy;
  @override
  Widget build(BuildContext context) => Scaffold(
    body: SafeArea(
      child: Column(
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(14, 7, 14, 7),
            child: Row(
              children: [
                Glass(
                  radius: 24,
                  child: Tap(
                    size: 44,
                    label: context.tr('返回', 'Back'),
                    onTap: () => Navigator.maybePop(context),
                    child: WebIcon(
                      root ? CupertinoIcons.xmark : CupertinoIcons.chevron_back,
                      size: 20,
                      color: context.ink,
                    ),
                  ),
                ),
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    child: Text(
                      title,
                      textAlign: TextAlign.center,
                      overflow: TextOverflow.ellipsis,
                      maxLines: 1,
                      style: const TextStyle(
                        fontWeight: FontWeight.w600,
                        fontSize: 18,
                      ),
                    ),
                  ),
                ),
                SizedBox(
                  width: 44,
                  height: 44,
                  child: busy ? const WaitPulse() : trailing,
                ),
              ],
            ),
          ),
          Expanded(
            child: Stack(
              fit: StackFit.expand,
              children: [
                body,
                const Positioned(
                  top: 0,
                  left: 0,
                  right: 0,
                  height: 10,
                  child: Mist(),
                ),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}

class _SettingsLabel extends StatelessWidget {
  const _SettingsLabel(this.title);
  final String title;
  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.centerLeft,
    child: Padding(
      padding: const EdgeInsets.fromLTRB(13, 23, 10, 9),
      child: Text(
        title,
        style: TextStyle(
          color: context.secondary,
          fontSize: 14,
          fontWeight: FontWeight.w500,
        ),
      ),
    ),
  );
}

class _SettingItem extends StatelessWidget {
  const _SettingItem(
    this.title, {
    this.detail,
    this.value,
    this.onTap,
    this.icon,
    this.trailing,
    this.destructive = false,
    this.checked = false,
    this.selectable = false,
  });
  final String title;
  final String? detail, value, icon;
  final Widget? trailing;
  final VoidCallback? onTap;
  final bool destructive, checked, selectable;
  @override
  Widget build(BuildContext context) {
    final color = destructive ? context.danger : context.ink;
    final row = Container(
      constraints: const BoxConstraints(minHeight: 53),
      padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 11),
      child: Row(
        children: [
          if (icon != null) ...[
            WebIcon.named(icon!, size: 21, color: color),
            const SizedBox(width: 13),
          ],
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  title,
                  style: TextStyle(
                    fontSize: 16,
                    height: 1.28,
                    color: color,
                    fontWeight: FontWeight.w400,
                  ),
                ),
                if (detail?.isNotEmpty == true) ...[
                  const SizedBox(height: 5),
                  if (selectable)
                    SelectableText(
                      detail!,
                      style: TextStyle(fontSize: 13, color: context.secondary),
                    )
                  else
                    Text(
                      detail!,
                      style: TextStyle(
                        fontSize: 13,
                        height: 1.35,
                        color: context.secondary,
                      ),
                    ),
                ],
              ],
            ),
          ),
          if (value != null) ...[
            const SizedBox(width: 10),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: MediaQuery.sizeOf(context).width * .36,
              ),
              child: Text(
                value!,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.right,
                style: TextStyle(fontSize: 15, color: context.secondary),
              ),
            ),
          ],
          if (trailing != null) ...[
            const SizedBox(width: 8),
            trailing!,
          ] else if (checked) ...[
            const SizedBox(width: 8),
            WebIcon(CupertinoIcons.check_mark, size: 18, color: context.tint),
          ] else if (onTap != null && !destructive) ...[
            const SizedBox(width: 5),
            WebIcon(
              CupertinoIcons.chevron_right,
              size: 15,
              color: context.quiet,
            ),
          ],
        ],
      ),
    );
    return onTap == null
        ? row
        : Tap(
            selected: checked,
            onTap: !IosSurface.available
                ? onTap
                : () {
                    // Bind the menu to its row, not just the settings page.
                    runZoned(onTap!, zoneValues: {_settingSource: context});
                  },
            scale: .98,
            child: row,
          );
  }
}

class _Section extends StatelessWidget {
  const _Section(this.title, this.items, {this.footer});
  final String title;
  final String? footer;
  final List<Widget> items;
  @override
  Widget build(BuildContext context) {
    if (items.isEmpty) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (title.isNotEmpty) _SettingsLabel(title),
        _Group(children: items),
        if (footer != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(13, 9, 13, 0),
            child: Text(
              footer!,
              style: TextStyle(
                color: context.secondary,
                fontSize: 13,
                height: 1.45,
              ),
            ),
          ),
      ],
    );
  }
}

final _settingSource = Object();

Future<String?> _quickSetting(
  BuildContext context,
  String title,
  Map<String, String> choices,
  String? selected,
  IconData icon, {
  Rect? source,
}) async {
  final keys = choices.keys.toList();
  final items = [
    for (final (i, key) in keys.indexed)
      MenuChoice(
        'choice$i',
        icon,
        choices[key]!,
        selected: selected == key,
        danger: key == 'remove' || key == 'delete',
      ),
  ];
  final choice = await (IosSurface.available
      ? nativeMenu(context, source ?? menuBounds(context), items, title: title)
      : panel<String>(context, title, (ctx) => menuChoices(ctx, items)));
  final index = items.indexWhere((item) => item.id == choice);
  return index < 0 ? null : keys[index];
}

Future<String?> _selectSetting(
  BuildContext context,
  String title,
  Map<String, String> choices, {
  String? selected,
}) async {
  final owner = Zone.current[_settingSource] as BuildContext?;
  if (IosSurface.available && choices.length <= 9 && owner != null) {
    if (!owner.mounted) return null;
    return _quickSetting(
      owner,
      title,
      choices,
      selected,
      CupertinoIcons.circle,
      source: menuBounds(owner),
    );
  }
  var search = '';
  return panel<String>(
    context,
    title,
    (ctx) => StatefulBuilder(
      builder: (ctx, update) {
        final visible = choices.entries
            .where(
              (e) =>
                  e.value.toLowerCase().contains(search) ||
                  e.key.toLowerCase().contains(search),
            )
            .toList();
        return Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (choices.length > 9)
              Padding(
                padding: const EdgeInsets.all(14),
                child: CupertinoSearchTextField(
                  style: TextStyle(color: ctx.ink),
                  placeholder: ctx.tr('搜索', 'Search'),
                  onChanged: (v) =>
                      update(() => search = v.trim().toLowerCase()),
                ),
              ),
            Flexible(
              child: ListView.builder(
                shrinkWrap: true,
                padding: const EdgeInsets.fromLTRB(12, 0, 12, 14),
                itemCount: visible.length,
                itemBuilder: (c, i) {
                  final e = visible[i];
                  return _SettingItem(
                    e.value,
                    checked: e.key == selected,
                    trailing: e.key == selected
                        ? WebIcon(
                            CupertinoIcons.check_mark,
                            size: 18,
                            color: ctx.tint,
                          )
                        : const SizedBox(width: 18),
                    onTap: () => Navigator.of(c).pop(e.key),
                  );
                },
              ),
            ),
          ],
        );
      },
    ),
  );
}

class _Field {
  const _Field(
    this.key,
    this.label, {
    this.initial = '',
    this.placeholder,
    this.lines = 1,
    this.choices,
    this.secret = false,
    this.optional = false,
    this.numeric = false,
    this.min,
    this.max,
    this.limit,
    this.validate,
  });
  final String key, label, initial;
  final String? placeholder;
  final Map<String, String>? choices;
  final int lines;
  final int? min, max, limit;
  final bool secret, optional, numeric;
  final String? Function(String)? validate;
}

Future<Map<String, String>?> _editSetting(
  BuildContext context,
  String title,
  List<_Field> fields, {
  String? note,
  String? submit,
}) => _openSettings(
  context,
  (c) =>
      _SettingsEditor(title: title, fields: fields, note: note, action: submit),
);

class _SettingsEditor extends StatefulWidget {
  const _SettingsEditor({
    required this.title,
    required this.fields,
    this.note,
    this.action,
  });
  final String title;
  final List<_Field> fields;
  final String? note, action;
  @override
  State<_SettingsEditor> createState() => _EditorState();
}

class _EditorState extends State<_SettingsEditor> {
  late final controllers = {
    for (final f in widget.fields)
      f.key: TextEditingController(text: f.initial),
  };
  final errors = <String, String>{};
  @override
  void dispose() {
    for (final c in controllers.values) {
      c.dispose();
    }
    super.dispose();
  }

  void submit() {
    errors.clear();
    final result = <String, String>{};
    for (final f in widget.fields) {
      final text = controllers[f.key]!.text;
      final value = f.secret ? text : text.trim();
      result[f.key] = value;
      if (value.isEmpty && !f.optional) {
        errors[f.key] = context.tr('请填写这一项', 'This field is required.');
      } else if (value.isNotEmpty && f.numeric) {
        final n = int.tryParse(value);
        if (n == null || n < (f.min ?? 0) || n > (f.max ?? 9007199254740991)) {
          errors[f.key] = f.max != null
              ? context.tr(
                  '请输入 ${f.min ?? 0} 至 ${f.max} 的整数',
                  'Use a whole number between ${f.min ?? 0} and ${f.max}.',
                )
              : context.tr(
                  '请输入不小于 ${f.min ?? 0} 的整数',
                  'Minimum: ${f.min ?? 0}',
                );
        }
      } else if (value.isNotEmpty && f.validate != null) {
        final message = f.validate!(value);
        if (message != null) errors[f.key] = message;
      }
    }
    if (errors.isNotEmpty) {
      setState(() {});
      return;
    }
    Navigator.pop(context, result);
  }

  @override
  Widget build(BuildContext context) => _SettingsFrame(
    title: widget.title,
    trailing: Tap(
      size: 44,
      label: widget.action ?? context.tr('保存', 'Save'),
      haptic: true,
      onTap: submit,
      child: WebIcon(CupertinoIcons.check_mark, size: 24, color: context.tint),
    ),
    body: ListView(
      padding: const EdgeInsets.fromLTRB(18, 8, 18, 28),
      children: [
        if (widget.note != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 4, 10, 2),
            child: Text(
              widget.note!,
              style: TextStyle(color: context.secondary, fontSize: 14),
            ),
          ),
        for (final field in widget.fields) ...[
          _SettingsLabel(field.label),
          if (field.choices != null)
            _Group(
              children: [
                _SettingItem(
                  field.choices![controllers[field.key]!.text] ??
                      controllers[field.key]!.text,
                  onTap: () async {
                    final choice = await _selectSetting(
                      context,
                      field.label,
                      field.choices!,
                      selected: controllers[field.key]!.text,
                    );
                    if (mounted && choice != null) {
                      setState(() => controllers[field.key]!.text = choice);
                    }
                  },
                ),
              ],
            )
          else
            TextField(
              controller: controllers[field.key],
              maxLines: field.lines,
              minLines: field.lines == 1 ? 1 : 3,
              obscureText: field.secret,
              autocorrect: false,
              enableSuggestions: false,
              enableIMEPersonalizedLearning: !field.secret,
              smartDashesType: SmartDashesType.disabled,
              smartQuotesType: SmartQuotesType.disabled,
              autofillHints: field.secret ? null : const [],
              maxLength: field.limit,
              keyboardType: field.numeric
                  ? TextInputType.number
                  : field.lines > 1
                  ? TextInputType.multiline
                  : TextInputType.text,
              inputFormatters: field.numeric
                  ? [FilteringTextInputFormatter.digitsOnly]
                  : null,
              style: TextStyle(fontSize: 16, color: context.ink),
              decoration: InputDecoration(
                hintText: field.placeholder,
                errorText: errors[field.key],
                errorMaxLines: 3,
                filled: true,
                fillColor: context.cell,
                contentPadding: const EdgeInsets.all(16),
                border: OutlineInputBorder(
                  borderSide: BorderSide.none,
                  borderRadius: BorderRadius.circular(17),
                ),
              ),
              onChanged: (_) {
                if (errors.remove(field.key) != null) setState(() {});
              },
            ),
        ],
        const SizedBox(height: 24),
        Tap(
          onTap: submit,
          haptic: true,
          scale: .98,
          child: Container(
            height: 50,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: context.ink,
              borderRadius: BorderRadius.circular(25),
            ),
            child: Text(
              widget.action ?? context.tr('保存', 'Save'),
              style: TextStyle(
                fontWeight: FontWeight.w600,
                color: context.paper,
              ),
            ),
          ),
        ),
      ],
    ),
  );
}
