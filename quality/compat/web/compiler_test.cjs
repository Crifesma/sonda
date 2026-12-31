#!/usr/bin/env node
'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const [, , compilerScriptArgument, compilerArgument] = process.argv;
assert.ok(compilerScriptArgument, 'Usage: compiler_test.cjs <compiler-script> <absolute-typescript-compiler-path>');
assert.ok(compilerArgument, 'Usage: compiler_test.cjs <compiler-script> <absolute-typescript-compiler-path>');
assert.ok(path.isAbsolute(compilerArgument), 'The TypeScript compiler path must be absolute.');

const compilerScript = path.resolve(compilerScriptArgument);
const temporaryRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'sonda-ts-reference-'));
const writeSource = (relativePath, text) => {
  const destination = path.join(temporaryRoot, relativePath);
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  fs.writeFileSync(destination, text, 'utf8');
};

function scan(mode) {
  const result = spawnSync(process.execPath, [compilerScript, compilerArgument, temporaryRoot, mode], {
    encoding: 'utf8',
    timeout: 60_000,
  });
  assert.equal(result.status, 0, `Scanner failed (${mode}): ${result.stderr}`);
  assert.equal(result.stderr, '', `Scanner wrote unexpected stderr (${mode}).`);
  return JSON.parse(result.stdout);
}

try {
  writeSource('generic.ts', [
    'function preserveGeneric<T>(value: T): T {',
    '  return value as T;',
    '}',
    '',
    'function narrowGeneric<T extends string | null>(value: T) {',
    '  if (value !== null) {',
    '    return value as T;',
    '  }',
    '  return value;',
    '}',
    '',
    'function narrowedNullable(value: string | null) {',
    '  if (value !== null) {',
    '    return value!;',
    '  }',
    '  return value;',
    '}',
    '',
    'function looseNullable(value: string | null) {',
    '  return value!;',
    '}',
    '',
    'const literal = "fixed" as const;',
    'function numeric(x: number) { return x as number; }',
  ].join('\n'));
  writeSource('missing-import.ts', [
    'import { absent } from "./not-present";',
    'export const unresolved = absent!;',
  ].join('\n'));

  const strict = scan('strict');
  const loose = scan('loose');
  assert.equal(strict.compilerVersion, '5.9.3');
  assert.equal(loose.compilerVersion, '5.9.3');
  assert.equal(strict.mode, 'strict');
  assert.equal(loose.mode, 'loose');
  assert.ok(strict.errors > 0, 'The unresolved import should be reported as an error.');
  assert.ok(loose.errors > 0, 'The unresolved import should be reported in loose mode too.');
  assert.ok(strict.elapsedMs >= 0 && strict.rssBytes > 0, 'Timing and RSS metrics should be present.');

  const strictCandidates = new Set(strict.candidates.map((candidate) => `${candidate.path}:${candidate.line}`));
  const looseCandidates = new Set(loose.candidates.map((candidate) => `${candidate.path}:${candidate.line}`));
  assert.ok(strictCandidates.has('generic.ts:2'), 'Exact generic identity assertion should be reported.');
  assert.ok(!strictCandidates.has('generic.ts:7'), 'A flow-narrowed generic assertion must not be reported.');
  assert.ok(strictCandidates.has('generic.ts:14'), 'A non-null assertion after explicit narrowing should be reported.');
  assert.ok(!strictCandidates.has('generic.ts:20'), 'A potentially-null strict assertion must be retained.');
  assert.ok(looseCandidates.has('generic.ts:20'), 'Loose null checking should expose the redundant non-null assertion.');
  assert.ok(strictCandidates.has('generic.ts:24'), 'Identity-preserving typed assertion should be reported.');
  assert.ok(!strictCandidates.has('generic.ts:23'), 'Const assertions must not be treated as redundant.');
  assert.ok(!strictCandidates.has('missing-import.ts:2'), 'An unresolved any-typed import must not become a candidate.');
  for (const candidate of [...strict.candidates, ...loose.candidates]) {
    assert.equal(candidate.rule, 'typescript/redundant-assertion');
    assert.equal(path.isAbsolute(candidate.path), false);
  }

  process.stdout.write(JSON.stringify({ status: 'ok', strict, loose }) + '\n');
} finally {
  fs.rmSync(temporaryRoot, { recursive: true, force: true });
}
