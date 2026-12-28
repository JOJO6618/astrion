import 'dart:async';

import 'package:flutter/cupertino.dart';

import 'ios_surface.dart';
import 'style.dart';

/// Reconcile the physical switch with the saved setting, including declined
/// confirmations, permission prompts and failed remote writes.
class PhoneSwitch extends StatefulWidget {
  const PhoneSwitch({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.id,
    this.nativeReady = true,
  });

  final bool nativeReady;
  final String label;
  final String? id;
  final bool value;
  final FutureOr<void> Function(bool)? onChanged;

  @override
  State<PhoneSwitch> createState() => _PhoneSwitchState();
}

class _PhoneSwitchState extends State<PhoneSwitch> {
  bool? pending;
  int revision = 0;

  @override
  void didUpdateWidget(PhoneSwitch oldWidget) {
    super.didUpdateWidget(oldWidget);
    if ((oldWidget.id ?? oldWidget.label) != (widget.id ?? widget.label)) {
      revision++;
      pending = null;
    }
  }

  Future<void> _change(bool next) async {
    final change = widget.onChanged;
    if (change == null || pending != null || next == widget.value) return;
    final token = ++revision;
    setState(() => pending = next);
    try {
      await change(next);
    } finally {
      if (mounted && token == revision) setState(() => pending = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!IosSurface.available) {
      return CupertinoSwitch(value: widget.value, onChanged: widget.onChanged);
    }
    final preview = Center(
      child: CupertinoSwitch(
        value: pending ?? widget.value,
        onChanged: widget.onChanged == null ? null : _change,
      ),
    );
    return AbsorbPointer(
      absorbing: pending != null,
      child: SizedBox(
        width: 64,
        height: 36,
        child: !widget.nativeReady
            ? preview
            : IosSurface(
                kind: SurfaceKind.toggle,
                dark: context.dark,
                fallback: preview,
                control: {
                  'scope': widget.id ?? widget.label,
                  'label': widget.label,
                  'value': pending ?? widget.value,
                  'enabled': widget.onChanged != null,
                  'still': context.still,
                  'revision': revision,
                },
                onAction: (action) => _change(action == 'on'),
              ),
      ),
    );
  }
}
