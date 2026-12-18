import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import ts from 'typescript';

const read = path => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8');

test('个性化表单的布尔字段都在 Host 设置中登记为布尔值', () => {
  const { defaults } = JSON.parse(read('backend-rust/src/web_assets/personalization/schema.json'));
  const source = ts.createSourceFile(
    'personalization.ts',
    read('static/src/stores/personalization.ts'),
    ts.ScriptTarget.Latest
  );
  const form = source.statements.find(
    node => ts.isInterfaceDeclaration(node) && node.name.text === 'PersonalForm'
  );
  assert.ok(form, '找不到 PersonalForm');
  const keys = form.members
    .filter(member => member.type?.kind === ts.SyntaxKind.BooleanKeyword)
    .map(member => member.name.text);
  assert.ok(keys.length > 0);
  assert.deepEqual(keys.filter(key => typeof defaults[key] !== 'boolean'), []);
});
