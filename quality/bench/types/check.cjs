// Offline benchmark for trusted TypeScript projects. No code generation or fixes.
const ts = require('typescript');
const path = require('node:path');

function candidate(node, checker, source) {
  if (ts.isAsExpression(node)) {
    if (node.type.getText(source) === 'const') return false;
  } else if (!ts.isNonNullExpression(node)) {
    return false;
  }
  const before = checker.getTypeAtLocation(node.expression);
  const uncertain = ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Never;
  return !(before.flags & uncertain) && before === checker.getTypeAtLocation(node);
}

function analyze(root, configFile, strict = false) {
  const overrides = strict ? {strictNullChecks: true} : {};
  const host = {...ts.sys, onUnRecoverableConfigFileDiagnostic() {
    throw new Error('No se pudo leer tsconfig');
  }};
  const config = ts.getParsedCommandLineOfConfigFile(configFile, overrides, host);
  if (!config || config.errors.length) throw new Error('Configuración TypeScript incompleta');
  const program = ts.createProgram(config.fileNames, config.options);
  const checker = program.getTypeChecker();
  const issues = [];
  for (const source of program.getSourceFiles()) {
    const file = path.relative(root, source.fileName).split(path.sep).join('/');
    if (source.isDeclarationFile || file.startsWith('../') || path.isAbsolute(file)
        || file.split('/').includes('node_modules')) continue;
    function visit(node) {
      if (candidate(node, checker, source)) {
        const start = source.getLineAndCharacterOfPosition(node.getStart(source));
        issues.push({path: file, line: start.line + 1, column: start.character + 1,
          rule: 'ts/redundant-assertion', kind: ts.SyntaxKind[node.kind]});
      }
      ts.forEachChild(node, visit);
    }
    visit(source);
  }
  return {version: ts.version, strictNullChecks: config.options.strictNullChecks
    ?? config.options.strict ?? false, issues};
}

module.exports = {analyze};
if (require.main === module) {
  const [root, config, flag] = process.argv.slice(2);
  if (!root || !config || (flag && flag !== '--strict-null')) {
    throw new Error('Uso: node check.cjs ROOT TSCONFIG [--strict-null]');
  }
  process.stdout.write(JSON.stringify(analyze(path.resolve(root), path.resolve(config),
    flag === '--strict-null')) + "\n");
}
