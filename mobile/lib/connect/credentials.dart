part of 'connect_gate.dart';

class _Credentials extends StatefulWidget {
  const _Credentials({
    super.key,
    required this.step,
    required this.address,
    required this.location,
    required this.submit,
    required this.busy,
    required this.back,
  });
  final ConnectStep step;
  final TextEditingController address;
  final String location;
  final void Function(String, String, String?) submit;
  final bool busy;
  final VoidCallback back;

  @override
  State<_Credentials> createState() => _CredentialsState();
}

class _CredentialsState extends State<_Credentials> {
  final username = TextEditingController();
  final secret = TextEditingController();
  final invitation = TextEditingController();
  bool registering = false;
  bool obscure = true;
  bool get server => widget.step == ConnectStep.server;
  bool get account => widget.step == ConnectStep.account;
  bool get canSubmit => server
      ? widget.address.text.trim().isNotEmpty
      : secret.text.isNotEmpty &&
            (!account ||
                username.text.trim().isNotEmpty &&
                    (!registering || invitation.text.trim().isNotEmpty));

  @override
  void dispose() {
    username.dispose();
    secret.dispose();
    invitation.dispose();
    super.dispose();
  }

  void _submit() {
    if (canSubmit && !widget.busy) {
      widget.submit(
        username.text,
        secret.text,
        registering ? invitation.text : null,
      );
    }
  }

  Widget _field(
    TextEditingController controller,
    String label, {
    bool last = true,
    bool hidden = false,
    TextInputType? type,
    String? autofill,
  }) => Container(
    constraints: const BoxConstraints(minHeight: 56),
    alignment: Alignment.center,
    decoration: BoxDecoration(
      color: context.wash,
      borderRadius: BorderRadius.circular(18),
    ),
    child: TextField(
      controller: controller,
      readOnly: widget.busy,
      autocorrect: false,
      enableSuggestions: false,
      autofillHints: autofill == null ? null : [autofill],
      textInputAction: last ? TextInputAction.done : TextInputAction.next,
      keyboardType: type,
      obscureText: hidden && obscure,
      smartDashesType: SmartDashesType.disabled,
      smartQuotesType: SmartQuotesType.disabled,
      textCapitalization: TextCapitalization.none,
      onSubmitted: last ? (_) => _submit() : null,
      style: TextStyle(fontSize: 17, letterSpacing: -.2, color: context.ink),
      decoration: InputDecoration(
        border: InputBorder.none,
        contentPadding: const EdgeInsets.symmetric(
          horizontal: 18,
          vertical: 15,
        ),
        hintText: label,
        hintStyle: TextStyle(color: context.secondary),
        suffixIcon: hidden
            ? Tap(
                size: 48,
                label: obscure
                    ? context.tr('显示密码', 'Show password')
                    : context.tr('隐藏密码', 'Hide password'),
                onTap: () => setState(() => obscure = !obscure),
                child: WebIcon(
                  obscure ? CupertinoIcons.eye : CupertinoIcons.eye_slash,
                  size: 20,
                  color: context.secondary,
                ),
              )
            : null,
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final title = server
        ? 'Astrion Remote'
        : account
        ? registering
              ? context.tr('创建账号', 'Create account')
              : context.tr('登录中转', 'Sign in to Relay')
        : context.tr('连接电脑', 'Connect to computer');
    final submit = server
        ? context.tr('连接', 'Connect')
        : account && registering
        ? context.tr('创建账号', 'Create account')
        : context.tr('登录', 'Sign in');
    return GestureDetector(
      behavior: HitTestBehavior.translucent,
      onTap: () => FocusScope.of(context).unfocus(),
      child: Column(
        children: [
          SizedBox(
            height: 54,
            child: widget.busy
                ? Align(
                    alignment: Alignment.centerRight,
                    child: Tap(
                      onTap: widget.back,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 21,
                          vertical: 12,
                        ),
                        child: Text(
                          context.tr('取消', 'Cancel'),
                          style: const TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.w500,
                          ),
                        ),
                      ),
                    ),
                  )
                : !server
                ? Align(
                    alignment: Alignment.centerLeft,
                    child: Padding(
                      padding: const EdgeInsets.only(left: 12),
                      child: Tap(
                        onTap: widget.busy ? null : widget.back,
                        size: 46,
                        label: MaterialLocalizations.of(
                          context,
                        ).backButtonTooltip,
                        child: const Center(
                          child: Glass(
                            child: SizedBox.square(
                              dimension: 40,
                              child: WebIcon(
                                CupertinoIcons.chevron_left,
                                size: 21,
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  )
                : null,
          ),
          Expanded(
            child: LayoutBuilder(
              builder: (context, box) => SingleChildScrollView(
                keyboardDismissBehavior:
                    ScrollViewKeyboardDismissBehavior.onDrag,
                child: ConstrainedBox(
                  constraints: BoxConstraints(minHeight: box.maxHeight),
                  child: Align(
                    alignment: const Alignment(0, -.29),
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 476),
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(26, 18, 26, 34),
                        child: AutofillGroup(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              const Center(child: _Mark()),
                              const SizedBox(height: 21),
                              Text(
                                title,
                                textAlign: TextAlign.center,
                                style: const TextStyle(
                                  fontSize: 29,
                                  fontWeight: FontWeight.w600,
                                  letterSpacing: -1.05,
                                  height: 1.21,
                                ),
                              ),
                              const SizedBox(height: 9),
                              Text(
                                server
                                    ? context.tr(
                                        '输入中转或电脑的 HTTPS 地址',
                                        'Enter a Relay or computer HTTPS address',
                                      )
                                    : widget.location,
                                textAlign: TextAlign.center,
                                maxLines: 2,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: 15,
                                  color: context.secondary,
                                  height: 1.37,
                                ),
                              ),
                              const SizedBox(height: 31),
                              if (server)
                                _field(
                                  widget.address,
                                  'relay.example.com',
                                  type: TextInputType.url,
                                )
                              else ...[
                                if (account) ...[
                                  _field(
                                    username,
                                    context.tr('账号', 'Username'),
                                    last: false,
                                    autofill: AutofillHints.username,
                                  ),
                                  const SizedBox(height: 10),
                                ],
                                _field(
                                  secret,
                                  account
                                      ? context.tr('密码', 'Password')
                                      : context.tr(
                                          '电脑端 Astrion 密码',
                                          'Astrion password on computer',
                                        ),
                                  hidden: true,
                                  last: !registering,
                                  type: TextInputType.visiblePassword,
                                  autofill: registering
                                      ? AutofillHints.newPassword
                                      : AutofillHints.password,
                                ),
                                AnimatedSize(
                                  alignment: Alignment.topCenter,
                                  duration: context.motion(glide),
                                  curve: settle,
                                  child: registering
                                      ? Padding(
                                          padding: const EdgeInsets.only(
                                            top: 10,
                                          ),
                                          child: _field(
                                            invitation,
                                            context.tr(
                                              '注册邀请码',
                                              'Invitation code',
                                            ),
                                          ),
                                        )
                                      : const SizedBox(width: double.infinity),
                                ),
                              ],
                              const SizedBox(height: 18),
                              ListenableBuilder(
                                listenable: Listenable.merge([
                                  widget.address,
                                  username,
                                  secret,
                                  invitation,
                                ]),
                                builder: (_, _) => _Primary(
                                  submit,
                                  canSubmit ? _submit : null,
                                  busy: widget.busy,
                                ),
                              ),
                              if (server && updates.supported)
                                Tap(
                                  onTap: () => openUpdateSettings(context),
                                  child: SizedBox(
                                    height: 46,
                                    child: Center(
                                      child: Text(
                                        context.tr('软件更新', 'Software update'),
                                        style: TextStyle(
                                          fontSize: 14,
                                          color: context.secondary,
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                              if (account)
                                Padding(
                                  padding: const EdgeInsets.only(top: 12),
                                  child: Tap(
                                    scale: .98,
                                    onTap: widget.busy
                                        ? null
                                        : () {
                                            setState(() {
                                              registering = !registering;
                                              invitation.clear();
                                              secret.clear();
                                              obscure = true;
                                            });
                                          },
                                    child: SizedBox(
                                      height: 46,
                                      child: Center(
                                        child: Text(
                                          registering
                                              ? context.tr(
                                                  '已有账号，去登录',
                                                  'Sign in instead',
                                                )
                                              : context.tr(
                                                  '使用邀请码注册',
                                                  'Register with an invitation',
                                                ),
                                          style: TextStyle(
                                            fontSize: 15,
                                            fontWeight: FontWeight.w500,
                                            color: context.ink,
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
