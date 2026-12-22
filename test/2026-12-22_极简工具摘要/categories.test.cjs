const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const test = require('node:test');
const { parse } = require('@vue/compiler-sfc');
const ts = require('typescript');

const read = path => readFileSync(join(__dirname, '../..', path), 'utf8');
const compile = source => ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS }
}).outputText;

// 与极简扫光测试一样，执行组件本身的声明，避免在测试中复制分类或计数算法。
function loadSummary(locale) {
  const file = 'static/src/components/chat/MinimalBlocks.vue';
  const script = parse(read(file)).descriptor.scriptSetup.content;
  const tree = ts.createSourceFile(file, script, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const names = [
    'getFirstLine', 'isSummaryIntentReady', 'getToolSummaryText', 'TOOL_CATEGORY_MAP',
    'CATEGORY_LABEL_KEYS', 'CATEGORY_ORDER', 'getToolCategory', 'getCompletedSummaryText'
  ];
  const nodes = tree.statements.filter(node => ts.isVariableStatement(node) &&
    node.declarationList.declarations.some(decl => names.includes(decl.name.getText(tree))));
  assert.equal(nodes.length, names.length);
  const source = nodes.map(node => node.getText(tree)).join('\n');
  const messages = {};
  for (const ns of ['chat', 'toolResults']) {
    const exports = {};
    new Function('exports', compile(read(`static/src/locales/${locale}/${ns}.ts`)))(exports);
    messages[ns] = exports.default;
  }
  const t = (key, { n }) => {
    const [ns, label] = key.split('.');
    const text = messages[ns][label];
    assert.match(text, /\{n\}/, `${locale} ${key}`);
    return text.replace('{n}', n);
  };
  return new Function('t', 'currentLocale', 'personalizationStore', compile(source) +
    '\nreturn { getToolCategory, getCompletedSummaryText };')(
    t, { value: locale }, { form: { tool_intent_enabled: true } }
  );
}

const tool = (name, args = {}) => ({ type: 'tool', tool: { name, arguments: args, status: 'completed' } });
const zh = loadSummary('zh-CN');
const en = loadSummary('en-US');
const summary = (...names) => zh.getCompletedSummaryText(names.map(name => tool(name)));

function registeredNames() {
  const schema = JSON.parse(read('backend-rust/src/web_assets/personalization/schema.json'));
  const names = new Set([...Object.values(schema.tool_categories), ...schema.tool_loading_registry]
    .flatMap(row => row.tools));
  // Chat 和评审有独立目录。额外入口按实际显示名核对，call_loaded_tool 显示为目标工具。
  const collect = (file, pattern) => {
    const matches = [...read(`backend-rust/src/${file}`).matchAll(pattern)];
    assert.ok(matches.length, `未能读取工具清单 ${file}`);
    for (const match of matches) names.add(match[1]);
  };
  collect('chat_mode/definitions.rs', /\btool\(\s*"(\w+)"/g);
  collect('project_git/review_tools.rs', /const \w+: &str = "(git_review_\w+)"/g);
  collect('interactions/tools.rs', /pub const \w+: &str = "(\w+)"/g);
  collect('runtime/computer_use.rs', /const NAME: &str = "(\w+)"/g);
  collect('runtime/tool_loading.rs', /const NAME: &str = "(\w+)"/g);
  collect('tools/media.rs', /const (?:IMAGE|VIDEO): &str = "(\w+)"/g);
  return [...names];
}

test('内置工具不得落入其他操作，两种语言均须显示实际次数', () => {
  const names = registeredNames();
  assert.deepEqual(names.filter(name => zh.getToolCategory(tool(name)) === 'other'), []);
  for (const name of names) {
    for (const api of [zh, en]) {
      assert.match(api.getCompletedSummaryText([tool(name), tool(name)]), /2/, name);
    }
  }
});

test('电脑操作按调用计数，批量步骤不重复计数，远程查看与切换分别显示', () => {
  const actions = [tool('computer_use', { action: 'click' }), { type: 'thinking' },
    tool('connect_remote_workspace'), tool('list_remote_workspaces'),
    tool('computer_use', { action: 'run_steps', arguments: { steps: [{}, {}] } }),
    tool('load_tools', { tool_names: ['read_skill', 'web_search'] })];
  assert.equal(zh.getCompletedSummaryText(actions),
    '操作了 2 次电脑，查看了 1 次远程工作区，切换了 1 次远程工作区，加载了 1 次工具');
  assert.equal(en.getCompletedSummaryText([actions[0], actions[4]]), 'Operated the computer 2 times');
});

test('Chat 与 Agent 复用记忆、对话分类，评审读取复用文件分类', () => {
  assert.equal(summary('search_chat_memory', 'read_chat_memory', 'update_chat_memory',
    'search_chat_history', 'read_chat_history', 'conversation_review'),
    '更新了 1 次记忆，查看了 2 次记忆，回顾了 3 次对话');
  assert.equal(summary('git_review_changes', 'git_review_diff', 'git_review_read', 'read_file'),
    '读取了 2 次文件，查看了 1 次 Git 变更，查看了 1 次 Git 差异');
});

test('保留单次意图、动态前缀与未知工具兜底', () => {
  assert.equal(zh.getCompletedSummaryText([tool('computer_use', { intent: '检查窗口' })]), '检查窗口');
  assert.equal(summary('browser_future', 'mcp__service__future', 'unknown', undefined, 'constructor'),
    '操作了 1 次浏览器，执行了 1 次 MCP 工具，执行了 3 次其他操作');
});
