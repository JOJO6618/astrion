import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

// Enum names are permanent platform IDs. Localized labels can change independently.
enum IconPose {
  close('贴脸', 'Close-up'),
  wink('眨眼', 'Wink'),
  smile('笑眼', 'Smile'),
  sleep('睡觉', 'Sleep'),
  up('抬头', 'Look up', backdrop: true),
  peek('探头', 'Peek', backdrop: true),
  pair('搭档', 'Pair', backdrop: true),
  original('经典', 'Classic');

  const IconPose(this.zh, this.en, {this.backdrop = false});
  final String zh, en;
  final bool backdrop;
}

enum AstaTint {
  apricot('杏橘', 'Apricot', 0xfff28c5e),
  cream('奶油', 'Cream', 0xfff3ece1),
  lilac('雾紫', 'Lilac', 0xffb3b6f4),
  mint('薄荷', 'Mint', 0xff93d7b5),
  sky('天蓝', 'Sky', 0xff6ea6f0),
  ink('墨', 'Ink', 0xff3a3a40);

  const AstaTint(this.zh, this.en, this.rgb);
  final String zh, en;
  final int rgb;
}

enum IconBackdrop {
  pearl('珍珠白', 'Pearl', 0xfffffefc, 0xffe9e5e1),
  blue('天空蓝', 'Sky blue', 0xff9febff, 0xff467af1),
  mint('薄荷绿', 'Mint green', 0xffbcf8ef, 0xff50c9aa),
  pink('樱花粉', 'Blossom', 0xffffdae9, 0xfff086ac),
  violet('薰衣草紫', 'Lavender', 0xffe5deff, 0xff9881f2),
  lemon('柠檬黄', 'Lemon', 0xfffff3b5, 0xffffc24b),
  deep('深海蓝', 'Deep sea', 0xff486eaa, 0xff15234b),
  graphite('石墨灰', 'Graphite', 0xff535661, 0xff1c1d25),
  peach('蜜桃橙', 'Peach', 0xffffe4ce, 0xffffa073),
  coral('珊瑚红', 'Coral', 0xffff9386, 0xffe32b4a),
  teal('孔雀青', 'Teal', 0xff18b8b0, 0xff00506a),
  aurora('极光紫', 'Aurora', 0xff398aff, 0xff9629eb);

  const IconBackdrop(this.zh, this.en, this.top, this.bottom);
  final String zh, en;
  final int top, bottom;
}

@immutable
class AppIconChoice {
  const AppIconChoice({
    this.pose = IconPose.close,
    this.tint = AstaTint.apricot,
    this.background = IconBackdrop.blue,
  });
  final IconPose pose;
  final AstaTint tint;
  final IconBackdrop background;
  static const primary = AppIconChoice();

  String get id {
    if (pose == IconPose.original) return 'asta_original';
    final base = 'asta_${pose.name}_${tint.name}';
    return pose.backdrop ? '${base}_${background.name}' : base;
  }

  String get asset => pose == IconPose.original
      ? 'assets/launcher/asta_original.png'
      : 'assets/launcher/$id.webp';

  AppIconChoice withOptions({
    IconPose? pose,
    AstaTint? tint,
    IconBackdrop? background,
  }) => AppIconChoice(
    pose: pose ?? this.pose,
    tint: tint ?? this.tint,
    background: background ?? this.background,
  );

  static final catalog = Map<String, AppIconChoice>.unmodifiable({
    for (final icon in _choices()) icon.id: icon,
  });

  static Iterable<AppIconChoice> _choices() sync* {
    for (final pose in IconPose.values) {
      if (pose == IconPose.original) {
        yield const AppIconChoice(pose: IconPose.original);
        continue;
      }
      for (final tint in AstaTint.values) {
        for (final background
            in pose.backdrop ? IconBackdrop.values : [primary.background]) {
          yield AppIconChoice(pose: pose, tint: tint, background: background);
        }
      }
    }
  }
}

/// Cache only for repainting visible surfaces. The OS is the source of truth.
class DeviceIcons {
  static const channel = MethodChannel('com.cyjai.astrion.mobile/app-icons');
  static final active = ValueNotifier<AppIconChoice?>(null);
  static Future<AppIconChoice>? _loading;
  static Future<AppIconChoice>? _applying;
  static int _generation = 0;

  static Future<AppIconChoice> read() =>
      _applying ??
      (_loading ??= _invoke(null).whenComplete(() => _loading = null));

  static Future<AppIconChoice> apply(AppIconChoice icon) {
    if (_applying != null) throw StateError('Icon switch in progress');
    return _applying = _invoke(icon).whenComplete(() => _applying = null);
  }

  static Future<AppIconChoice> _invoke(AppIconChoice? desired) async {
    final owner = ++_generation;
    final id = await channel.invokeMethod<String>(
      desired == null ? 'current' : 'apply',
      desired?.id,
    );
    final found = AppIconChoice.catalog[id];
    if (found == null || (desired != null && desired.id != id)) {
      throw StateError('System icon differs from the requested icon');
    }
    if (owner == _generation) active.value = found;
    return found;
  }
}

class IconArtwork extends StatelessWidget {
  const IconArtwork(this.icon, this.size, {super.key});
  final AppIconChoice icon;
  final double size;
  @override
  Widget build(BuildContext context) => ClipRRect(
    borderRadius: BorderRadius.circular(size * .223),
    // Build 29's untouched 1024px Flutter asset has a 100px transparent margin.
    child: Transform.scale(
      scale: icon.pose == IconPose.original ? 1024 / 824 : 1,
      child: Image.asset(
        icon.asset,
        width: size,
        height: size,
        filterQuality: FilterQuality.medium,
        excludeFromSemantics: true,
        gaplessPlayback: true,
      ),
    ),
  );
}

class CurrentAppIcon extends StatefulWidget {
  const CurrentAppIcon(this.size, {super.key});
  final double size;
  @override
  State<CurrentAppIcon> createState() => _CurrentAppIconState();
}

class _CurrentAppIconState extends State<CurrentAppIcon> {
  @override
  void initState() {
    super.initState();
    // The connection screen must remain usable even when the platform API is absent.
    DeviceIcons.read().ignore();
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<AppIconChoice?>(
    valueListenable: DeviceIcons.active,
    builder: (_, current, _) =>
        IconArtwork(current ?? AppIconChoice.primary, widget.size),
  );
}
