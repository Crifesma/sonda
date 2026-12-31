const assert = require('node:assert/strict');
const {test} = require('node:test');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {analyze} = require('./check.cjs');

test('preserve const, unknown and necessary assertions; respect nullability', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'types-'));
  t.after(() => fs.rmSync(root, {recursive: true, force: true}));
  const config = path.join(root, 'tsconfig.json');
  fs.writeFileSync(config, '{"compilerOptions":{"strictNullChecks":false}}');
  fs.writeFileSync(path.join(root, 'input.ts'), [
    'declare const value: string | null;',
    'declare const nameValue: string;',
    'declare const mystery: unknown;',
    'const a = value!;',
    'const b = nameValue as string;',
    'const c = mystery as string;',
    'const d = 3 as const;',
    'const e = mystery as unknown;',
  ].join('\n'));
  assert.deepEqual(analyze(root, config).issues.map(i => i.line), [4, 5]);
  assert.deepEqual(analyze(root, config, true).issues.map(i => i.line), [5]);
});
