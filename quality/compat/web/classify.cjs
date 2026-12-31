// Offline syntax triage. Only load a trusted compiler, never target code.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const compiler = process.argv[2];
if (!compiler || !path.isAbsolute(compiler)) throw new Error('Supply a trusted compiler path');
const ts = require(compiler);
if (ts.version !== '5.9.3') throw new Error('Expected TypeScript 5.9.3');

function category(node) {
  if (ts.isNonNullExpression(node)) {
    if (ts.isIdentifier(node.expression)) return 'binding-nullability';
    if (ts.isCallExpression(node.expression)) return 'call-nullability';
    return 'member-or-expression-nullability';
  }
  const target = node.type;
  if (target.kind === ts.SyntaxKind.AnyKeyword) return 'any';
  if (ts.isTypeReferenceNode(target)) {
    return target.typeArguments?.length ? 'generic' : 'named';
  }
  if (ts.isUnionTypeNode(target) || ts.isIntersectionTypeNode(target)) return 'compound';
  return 'primitive-or-other';
}

function classify({ project, path: file, source, lines }) {
  const tree = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true);
  const ranges = [];
  const lineAt = pos => tree.getLineAndCharacterOfPosition(pos).line + 1;
  function visit(node) {
    if (ts.isNonNullExpression(node) || ts.isAsExpression(node) || ts.isTypeAssertionExpression(node)) {
      ranges.push({ first: lineAt(node.getStart(tree)), last: lineAt(node.end), kind: category(node) });
    }
    ts.forEachChild(node, visit);
  }
  visit(tree);
  return lines.map(line => {
    const matches = ranges.filter(r => r.first <= line && line <= r.last);
    const kinds = new Set(matches.map(r => r.kind));
    const reason = kinds.size === 1 ? matches[0].kind : 'ambiguous-or-unmapped';
    return { project, path: file, line, reason, candidates: matches.length };
  });
}

const inputs = JSON.parse(fs.readFileSync(0, 'utf8'));
process.stdout.write(JSON.stringify(inputs.flatMap(classify)) + '\n');
