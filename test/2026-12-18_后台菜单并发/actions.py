"""Map a case to an exact AX token or current window-local screenshot pixel."""
from targets import Driver, Row, check, owned_window

NATIVE = {
    'popup': ('Popup417', 'AXPopUpButton'), 'pull': ('Pull417', 'AXMenuButton'),
    'combo': ('Combo417', 'AXComboBox'), 'comboButton': ('Combo417','AXButton'),
    'swift': ('SwiftMenu417', None), 'segment': ('Segment417','AXMenuButton'),
    'toolbar': ('Toolbar417','AXButton'), 'nested': ('Nested417','AXButton'),
    'popover': ('Popover417','AXButton'), 'color': ('Color417','AXButton'),
    'sheet': ('Sheet417','AXButton'), 'plain': ('Button417','AXButton'),
    'bar': ('Lab417','AXMenuBarItem'), 'editor': ('Editor417','AXTextArea')}
WORD = {**{k: (label,'AXMenuButton') for k,label in {
    'fontColor':'字体颜色','highlight':'文本突出显示颜色','underline':'下划线',
    'case':'更改大小写','bullets':'项目符号','numbering':'编号','levels':'多级列表',
    'spacing':'行和段落间距','shading':'底纹','border':'边框','layout':'中文版式',
    'quick':'自定义快速访问工具栏'}.items()}, 'font': ('字体:', 'AXComboBox'),
    'size': ('字号:', 'AXComboBox'), 'format': ('格式','AXMenuBarItem')}
WEB = {'select': ('SelectWeb417','AXPopUpButton'), 'custom': ('CustomWeb417','AXButton'),
       'context': ('ContextWeb417','AXButton'), 'default': ('DefaultWeb417','AXButton'),
       'date': ('Date417','AXDateField'), 'color': ('ColorWeb417','AXColorWell'),
       'plain': ('ButtonWeb417','AXButton')}


def find(tree: Row, name: str, role: str | None = None) -> list[Row]:
    return [e for e in tree['elements'] if (not role or role == e['role']) and
            name in (e.get('title'), e.get('label'), e.get('name'), e.get('description'))]


def prepare(d: Driver, w: Row, app: str, case: str) -> tuple[str, Row, str]:
    name, method = case.split('.')
    declared = {'native':NATIVE, 'word':WORD}.get(app, WEB)
    ref = dict(pid=w['pid'], window_id=w['id'])
    if method == 'invoke':
        check(app == 'native' and name == 'bar','invoke_target')
        return 'invoke_menu',dict(**ref,path=['Lab417','Select417'],delivery_mode='background'),'AXMenuBarItem'
    pixels = method in ('point','arrow','right')
    tree = d.tree(w,pixels)
    candidates = find(tree,*declared[name])
    check(len(candidates)==1,'ambiguous_'+name)
    e = candidates[0]
    args = dict(delivery_mode='background',post_action_wait='none')
    if pixels:
        f, b = e['frame'],w['bounds']
        x = f['x'] + (f['w'] - 7 if method=='arrow' else f['w']/2) - b['x']
        y = f['y'] + f['h']/2 - b['y']
        check(tree['screenshot_frame_valid'] and 0<x<b['width'] and 0<y<b['height'] and f['w']>7,'bad_pixel')
        args.update(**ref,x=int(x*tree['screenshot_width']/b['width']),
                    y=int(y*tree['screenshot_height']/b['height']),button='right' if method=='right' else 'left')
    else:
        args['element_token'] = e['element_token']
        if method == 'value':
            check(name in ('popup','select','combo','swift') and app != 'word','unsupported_value')
            args.pop('delivery_mode')
            return 'set_value',dict(**args,value='Select417'),e['role']
        if method in ('space','down','return','up'):
            return 'press_key',dict(**args,key=method),e['role']
        if method == 'show':
            args['action'] = 'show_menu'
        else:
            check(method == 'ax','unknown_method')
    return 'click',args,e['role']


def send(d: Driver, w: Row, cmd: str, args: Row) -> Row:
    owned_window(w)
    res = d.call(cmd,args)
    data = res.get('structuredContent',{})
    return dict(code=data.get('reason') or data.get('code'),error=bool(res.get('isError')),
                effect=data.get('effect'),route=data.get('route'),disturbed=bool(data.get('user_disturbance')))


def choose(d: Driver, w: Row, label: str) -> str:
    candidates = [e for e in find(d.tree(w), label) if e.get('element_token') and
                  (e.get('frame') or {}).get('w', 0) > 0 and e.get('enabled', True)]
    selected = [e for e in candidates if e['role'] in ('AXMenuItem', 'AXButton', 'AXStaticText', 'AXRow')
                and 'AXPress' in e.get('actions', [])]
    action = 'press'
    if w['title'] == 'Matrix417 Native' and label == 'Select417':
        # AppKit lists the same synthetic segment item under two AX parents.
        if len(selected) == 2 and all(e['role'] == 'AXMenuItem' and e['frame'] == selected[0]['frame']
                                      and e['actions'] == selected[0]['actions'] for e in selected):
            selected = selected[:1]
        if not selected:
            selected = [e for e in candidates if e['role'] == 'AXTextField' and 'AXConfirm' in e.get('actions', [])]
            action = 'confirm'
    if len(selected) != 1:
        return 'matches_' + str(len(selected))
    r = d.call('click', dict(element_token=selected[0]['element_token'], action=action,
                             delivery_mode='background', post_action_wait='none'))
    return 'error' if r.get('isError') else 'sent'
