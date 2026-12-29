part of 'welcome_copy.dart';

// IDs match the reviewed copy. Keep one ID across locales and both layouts.
class _Greeting {
  const _Greeting(this.zh, this.en, this.emoji, {this.namedZh, this.namedEn});

  final String zh, en, emoji;
  final String? namedZh, namedEn;

  String render(bool chinese, String name) {
    final plain = chinese ? zh : en;
    if (name.isEmpty) return '$plain $emoji';
    final variant = chinese ? namedZh : namedEn;
    final line =
        variant?.replaceFirst('{name}', name) ??
        '$plain${chinese ? '，' : ', '}$name';
    return '$line $emoji';
  }
}

const _greetings = {
  'H01': _Greeting(
    '哈啰，夜猫子',
    'Hello, night owl',
    '🦉',
    namedZh: '哈啰，{name}',
    namedEn: 'Hello, {name}',
  ),
  'H02': _Greeting(
    '嘿，还醒着呀',
    'Still up?',
    '🌙',
    namedZh: '还醒着呀，{name}',
    namedEn: 'Still up, {name}?',
  ),
  'H03': _Greeting('深夜好', 'Hello there', '🌙'),
  'H04': _Greeting('早安', 'Morning', '☀️'),
  'H05': _Greeting('早上好', 'Good morning', '👋'),
  'H06': _Greeting(
    '新的一天，早上好',
    'Good morning',
    '☀️',
    namedZh: '早呀，{name}',
    namedEn: 'Good morning, {name}',
  ),
  'H07': _Greeting('中午好', 'Good afternoon', '👋'),
  'H08': _Greeting('午安', 'Hello there', '☕'),
  'H09': _Greeting('下午好', 'Good afternoon', '👋'),
  'H10': _Greeting('午后好', 'Good afternoon', '☕'),
  'H11': _Greeting('晚上好', 'Good evening', '🌙'),
  'H12': _Greeting('晚上好', 'Good evening', '👋'),
  'H13': _Greeting('夜深了', 'It’s getting late', '🌙'),
  'W01': _Greeting('新的一周开始啦', 'Here’s to a new week', '☀️'),
  'W02': _Greeting('一周过半啦', 'Halfway through the week', '🙌'),
  'W03': _Greeting('周五快乐', 'Happy Friday', '🎉'),
  'W04': _Greeting('快到周末啦', 'Almost the weekend', '🙌'),
  'W05': _Greeting('周末愉快', 'Happy weekend', '🌿'),
  'W06': _Greeting('周六快乐', 'Happy Saturday', '☀️'),
  'W07': _Greeting('周日好', 'Happy Sunday', '👋'),
  'W08': _Greeting('周末的尾巴', 'A little weekend left', '🌙'),
};

class _Question {
  const _Question(
    this.tone,
    this.zh,
    this.en, [
    this.workspaceZh,
    this.workspaceEn,
  ]);

  final WelcomeTone tone;
  final String zh, en;
  final String? workspaceZh, workspaceEn;
}

const _daily = WelcomeTone.daily;
const _creative = WelcomeTone.creative;
const _playful = WelcomeTone.playful;

const _questions = {
  // Chat · general
  'C01': _Question(_daily, '今天想聊聊什么？', 'What’s on your mind today?'),
  'C02': _Question(_daily, '有什么想和我分享的？', 'Anything you’d like to share?'),
  'C03': _Question(
    _daily,
    '最近在琢磨什么？',
    'What have you been thinking about lately?',
  ),
  'C04': _Question(_creative, '有什么让你好奇的事？', 'What are you curious about?'),
  'C05': _Question(
    _creative,
    '有什么想一起弄明白的？',
    'What shall we figure out together?',
  ),
  'C06': _Question(_playful, '聊点好玩的？', 'Want to talk about something fun?'),
  'C07': _Question(_playful, '最近有什么新鲜事？', 'What’s new with you?'),
  // Chat · local time
  'C08': _Question(_daily, '这么晚了，想聊聊什么？', 'What’s on your mind at this hour?'),
  'C09': _Question(
    _playful,
    '是灵感来了，还是单纯不困？',
    'A spark of inspiration, or just wide awake?',
  ),
  'C10': _Question(_creative, '有什么新点子冒出来了？', 'Any new ideas popping up?'),
  'C11': _Question(_daily, '是什么让你还没睡？', 'What’s keeping you up?'),
  'C12': _Question(_daily, '今天有什么新计划？', 'Any plans for today?'),
  'C13': _Question(
    _creative,
    '今天有什么想试试的？',
    'What would you like to try today?',
  ),
  'C14': _Question(
    _playful,
    '今天最期待的事是什么？',
    'What are you looking forward to today?',
  ),
  'C15': _Question(_daily, '午间想聊点什么？', 'What’s on your mind over lunch?'),
  'C16': _Question(_creative, '今天有什么新发现？', 'Found anything interesting today?'),
  'C17': _Question(_playful, '午饭配个什么话题？', 'What goes well with lunch?'),
  'C18': _Question(_daily, '今天过得还顺利吗？', 'How’s your day going?'),
  'C19': _Question(
    _creative,
    '这两天在琢磨什么新点子？',
    'What new ideas have you been exploring?',
  ),
  'C20': _Question(
    _playful,
    '这会儿想聊点什么？',
    'What do you feel like chatting about?',
  ),
  'C21': _Question(_daily, '今天过得怎么样？', 'How was your day?'),
  'C22': _Question(
    _creative,
    '今晚想一起聊聊什么新想法？',
    'What idea shall we explore tonight?',
  ),
  'C23': _Question(
    _playful,
    '今天有没有什么值得吐槽的？',
    'Anything you want to vent about today?',
  ),
  'C24': _Question(_daily, '今天有什么事让你印象特别深？', 'What stood out to you today?'),
  'C25': _Question(
    _creative,
    '有什么想法值得慢慢聊？',
    'Any ideas worth talking through?',
  ),
  'C26': _Question(_playful, '聊点轻松的？', 'In the mood for a light chat?'),
  // Chat · day of the week
  'C27': _Question(
    _daily,
    '新的一周，想从哪儿聊起？',
    'What shall we talk about first this week?',
  ),
  'C28': _Question(_creative, '这周有什么新想法？', 'Any fresh ideas for this week?'),
  'C29': _Question(_playful, '周末过得怎么样？', 'How was your weekend?'),
  'C30': _Question(_daily, '这周过得怎么样？', 'How’s your week going?'),
  'C31': _Question(
    _creative,
    '这周有什么让你好奇的事？',
    'What caught your interest this week?',
  ),
  'C32': _Question(
    _daily,
    '这周有什么想分享的？',
    'Anything from this week you’d like to share?',
  ),
  'C33': _Question(_playful, '周末有什么安排？', 'Any weekend plans?'),
  'C34': _Question(
    _creative,
    '这周发现了什么好玩的东西？',
    'What fun things did you discover this week?',
  ),
  'C35': _Question(_playful, '周末了，聊点轻松的？', 'How about a little weekend chat?'),
  'C36': _Question(
    _creative,
    '周末有什么想慢慢琢磨的？',
    'What would you like to explore this weekend?',
  ),
  'C37': _Question(_daily, '这个周末过得怎么样？', 'How was your weekend?'),
  'C38': _Question(
    _playful,
    '周末是不是过得有点快？',
    'Did the weekend fly by for you too?',
  ),

  // Agent · generic question first, then the version with a short workspace.
  'A01': _Question(
    _daily,
    '今天我们一起做点什么？',
    'What shall we do together today?',
    '今天我们在 {workspace} 里做点什么？',
    'What shall we do in {workspace} today?',
  ),
  'A02': _Question(
    _daily,
    '今天想做些什么？',
    'What would you like to do today?',
    '今天想在 {workspace} 里做些什么？',
    'What would you like to do in {workspace} today?',
  ),
  'A03': _Question(
    _daily,
    '我们先从哪儿开始？',
    'Where shall we start?',
    '我们先看看 {workspace} 的哪一部分？',
    'Which part of {workspace} shall we look at first?',
  ),
  'A04': _Question(
    _daily,
    '今天想先动手做什么？',
    'What shall we start with today?',
    '今天想对 {workspace} 做些什么？',
    'What would you like to change in {workspace} today?',
  ),
  'A05': _Question(
    _creative,
    '今天我们一起构建什么？',
    'What are we building today?',
    '今天我们在 {workspace} 中构建什么？',
    'What are we building in {workspace} today?',
  ),
  'A06': _Question(
    _creative,
    '今天想实现什么？',
    'What would you like to make today?',
    '今天想为 {workspace} 实现什么？',
    'What shall we make for {workspace} today?',
  ),
  'A07': _Question(
    _creative,
    '今天想创造点什么？',
    'What would you like to create today?',
    '今天想在 {workspace} 中创造什么？',
    'What shall we create in {workspace} today?',
  ),
  'A08': _Question(
    _creative,
    '今天我们把哪个想法变成现实？',
    'Which idea shall we bring to life today?',
    '今天想在 {workspace} 里实现哪个想法？',
    'Which idea shall we try in {workspace} today?',
  ),
  'A09': _Question(
    _playful,
    '今天我们折腾点什么？',
    'What shall we tinker with today?',
    '今天我们在 {workspace} 里折腾点什么？',
    'What shall we tinker with in {workspace} today?',
  ),
  'A10': _Question(
    _playful,
    '想试点什么新东西？',
    'Want to try something new?',
    '想给 {workspace} 添点什么新东西？',
    'What’s something new we could add to {workspace}?',
  ),
  'A11': _Question(
    _playful,
    '又有什么新点子了？',
    'Got another idea?',
    '又有关于 {workspace} 的新点子了？',
    'Got a new idea for {workspace}?',
  ),
  'A12': _Question(
    _playful,
    '来吧，今天做点什么？',
    'So, what are we up to today?',
    '来吧，今天在 {workspace} 里做点什么？',
    'So, what are we up to in {workspace} today?',
  ),
  // Agent · local time
  'A13': _Question(
    _daily,
    '今晚想一起看看什么？',
    'What shall we look at tonight?',
    '今晚想看看 {workspace} 的哪一块？',
    'Which part of {workspace} shall we explore tonight?',
  ),
  'A14': _Question(
    _creative,
    '今夜想试试哪个点子？',
    'Which idea shall we try tonight?',
    '今夜想在 {workspace} 里试试哪个点子？',
    'Which idea shall we try in {workspace} tonight?',
  ),
  'A15': _Question(
    _playful,
    '又有灵感了？',
    'Another spark of inspiration?',
    '又想到怎么改 {workspace} 了？',
    'Got another idea for changing {workspace}?',
  ),
  'A16': _Question(
    _daily,
    '今天想从哪儿开始？',
    'Where shall we start today?',
    '今天想从 {workspace} 的哪儿开始？',
    'Where shall we start in {workspace} today?',
  ),
  'A17': _Question(
    _creative,
    '今天想先试试哪个想法？',
    'Which idea shall we try first today?',
    '今天想先给 {workspace} 加点什么？',
    'What shall we add to {workspace} first today?',
  ),
  'A18': _Question(
    _playful,
    '今天想捣鼓点什么？',
    'What sounds fun to try today?',
    '今天想在 {workspace} 里捣鼓点什么？',
    'What sounds fun to try in {workspace} today?',
  ),
  'A19': _Question(
    _daily,
    '这会儿想一起看看什么？',
    'What shall we take a look at?',
    '这会儿想看看 {workspace} 的哪一块？',
    'Which part of {workspace} shall we look at?',
  ),
  'A20': _Question(
    _creative,
    '想试个新点子吗？',
    'Want to try a new idea?',
    '想在 {workspace} 里试个新点子吗？',
    'Want to try a new idea in {workspace}?',
  ),
  'A21': _Question(
    _playful,
    '想试点不一样的吗？',
    'Want to try something different?',
    '想给 {workspace} 来点小变化吗？',
    'Want to try a little change in {workspace}?',
  ),
  'A22': _Question(
    _daily,
    '今天想把什么改得更顺手？',
    'What could we make easier to use today?',
    '今天想把 {workspace} 的哪儿改得更顺手？',
    'What could we make easier to use in {workspace}?',
  ),
  'A23': _Question(
    _creative,
    '我们来做点什么新东西？',
    'What new thing shall we make?',
    '我们来给 {workspace} 加点什么？',
    'What shall we add to {workspace}?',
  ),
  'A24': _Question(
    _playful,
    '这会儿想玩点什么？',
    'What shall we play around with?',
    '这会儿想在 {workspace} 里玩点什么？',
    'What shall we play around with in {workspace}?',
  ),
  'A25': _Question(
    _daily,
    '今晚想一起试试什么？',
    'What shall we try together tonight?',
    '今晚想在 {workspace} 里试试什么？',
    'What shall we try in {workspace} tonight?',
  ),
  'A26': _Question(
    _creative,
    '今晚想把哪个点子做出来？',
    'Which idea shall we bring to life tonight?',
    '今晚想把哪个点子做进 {workspace}？',
    'Which idea shall we add to {workspace} tonight?',
  ),
  'A27': _Question(
    _playful,
    '今晚想捣鼓点什么？',
    'What sounds fun to try tonight?',
    '今晚想在 {workspace} 里捣鼓点什么？',
    'What sounds fun to try in {workspace} tonight?',
  ),
  'A28': _Question(
    _daily,
    '想一起看看什么？',
    'What shall we look at together?',
    '想一起看看 {workspace} 的哪一块？',
    'Which part of {workspace} shall we explore?',
  ),
  'A29': _Question(
    _creative,
    '想试试什么新想法？',
    'What new idea shall we try?',
    '想在 {workspace} 里试试什么新想法？',
    'What new idea shall we try in {workspace}?',
  ),
  'A30': _Question(
    _playful,
    '想玩点什么新花样？',
    'What shall we do differently?',
    '想给 {workspace} 换个什么花样？',
    'What shall we try differently in {workspace}?',
  ),
  // Agent · day of the week
  'A31': _Question(
    _daily,
    '这周我们先做什么？',
    'What shall we do first this week?',
    '这周我们在 {workspace} 里先做什么？',
    'What shall we do first in {workspace} this week?',
  ),
  'A32': _Question(
    _creative,
    '这周我们一起构建什么？',
    'What are we building this week?',
    '这周我们在 {workspace} 中构建什么？',
    'What are we building in {workspace} this week?',
  ),
  'A33': _Question(
    _playful,
    '这周想折腾点什么？',
    'What shall we tinker with this week?',
    '这周想在 {workspace} 里折腾点什么？',
    'What shall we tinker with in {workspace} this week?',
  ),
  'A34': _Question(
    _daily,
    '这周想把什么改得更顺手？',
    'What could we make easier to use this week?',
    '这周想把 {workspace} 的哪儿改得更顺手？',
    'What could we improve in {workspace} this week?',
  ),
  'A35': _Question(
    _creative,
    '这周想做点什么新东西？',
    'What shall we make this week?',
    '这周想给 {workspace} 加点什么？',
    'What shall we add to {workspace} this week?',
  ),
  'A36': _Question(
    _creative,
    '周末想试试哪个点子？',
    'Which idea shall we try this weekend?',
    '周末想在 {workspace} 里试试哪个点子？',
    'Which idea shall we try in {workspace} this weekend?',
  ),
  'A37': _Question(
    _playful,
    '周五了，想做点什么好玩的？',
    'It’s Friday. What sounds fun to make?',
    '周五了，想给 {workspace} 加点什么好玩的？',
    'What fun Friday addition could we make to {workspace}?',
  ),
  'A38': _Question(
    _daily,
    '这个周末想一起做点什么？',
    'What shall we do together this weekend?',
    '这个周末想在 {workspace} 里做点什么？',
    'What shall we do in {workspace} this weekend?',
  ),
  'A39': _Question(
    _playful,
    '周五了，想玩点什么？',
    'What sounds fun this Friday?',
    '周五了，想在 {workspace} 里玩点什么？',
    'What shall we play with in {workspace} this Friday?',
  ),
  'A40': _Question(
    _daily,
    '周末想试点什么？',
    'What shall we try this weekend?',
    '周末想在 {workspace} 里试点什么？',
    'What shall we try in {workspace} this weekend?',
  ),
  'A41': _Question(
    _creative,
    '周末想实现什么想法？',
    'What idea shall we bring to life this weekend?',
    '周末想在 {workspace} 里实现什么想法？',
    'What shall we build in {workspace} this weekend?',
  ),
  'A42': _Question(
    _playful,
    '周末想捣鼓点什么？',
    'What shall we tinker with this weekend?',
    '周末想在 {workspace} 里捣鼓点什么？',
    'What shall we tinker with in {workspace} this weekend?',
  ),
  'A43': _Question(
    _daily,
    '这个周末，想试点什么新东西？',
    'Anything new to try this weekend?',
    '这个周末，想给 {workspace} 添点什么？',
    'What shall we add to {workspace} this weekend?',
  ),
  'A44': _Question(
    _creative,
    '这个周末，有什么灵感想试试？',
    'Any ideas from this weekend to try out?',
    '这个周末，有什么灵感想用在 {workspace} 上？',
    'Any ideas from this weekend to try in {workspace}?',
  ),
};
