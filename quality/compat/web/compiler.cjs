#!/usr/bin/env node
'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { performance } = require('node:perf_hooks');

function fail(message) {
  process.stderr.write(`${message}\n`);
  process.exit(2);
}

function isWithin(parent, candidate) {
  const relative = path.relative(parent, candidate);
  return relative === '' || (!relative.startsWith(`..${path.sep}`) && relative !== '..' && !path.isAbsolute(relative));
}

function regularFile(fileName) {
  try {
    return fs.lstatSync(fileName).isFile();
  } catch {
    return false;
  }
}

function collectSources(root) {
  const files = [];
  const visit = (directory) => {
    for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
      const fullPath = path.join(directory, entry.name);
      if (entry.isDirectory()) {
        visit(fullPath);
      } else if (entry.isFile() && /\.tsx?$/.test(entry.name) && regularFile(fullPath)) {
        files.push(path.resolve(fullPath));
      }
    }
  };
  visit(root);
  return files.sort();
}

function inputs() {
  const [, , compilerArgument, rootArgument, mode] = process.argv;
  if (process.argv.length !== 5 || !compilerArgument || !rootArgument || !['strict', 'loose'].includes(mode)) {
    fail('Usage: compiler.cjs <absolute-compiler-path> <plain-export-root> <strict|loose>');
  }
  if (!path.isAbsolute(compilerArgument)) {
    fail('The compiler path must be absolute.');
  }

  const compilerStat = fs.lstatSync(compilerArgument);
  if (!compilerStat.isFile()) {
    fail('The compiler path must name a regular file, not a symlink or directory.');
  }
  const compilerPath = fs.realpathSync(compilerArgument);
  const ts = require(compilerPath);
  if (ts.version !== '5.9.3') {
    fail(`Expected TypeScript 5.9.3; received ${String(ts.version)}.`);
  }

  const rootPath = path.resolve(rootArgument);
  if (!fs.statSync(rootPath).isDirectory()) {
    fail('The plain-export root must be a directory.');
  }
  const root = fs.realpathSync(rootPath);
  return {ts, root, mode};
}

function main() {
  const {ts,root,mode} = inputs();
  const rootFiles = collectSources(root);
  const rootFileSet = new Set(rootFiles);
  const compilerLibRoot = fs.realpathSync(path.dirname(ts.getDefaultLibFilePath({})));
  const options = {
    allowJs: false,
    allowNonTsExtensions: false,
    checkJs: false,
    jsx: ts.JsxEmit.Preserve,
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Classic,
    noEmit: true,
    skipLibCheck: true,
    strictNullChecks: mode === 'strict',
    target: ts.ScriptTarget.ESNext,
    types: [],
    typeRoots: [],
  };

  const host = isolatedHost(ts, options, root, rootFileSet, compilerLibRoot);
  return inspect(ts, mode, root, rootFiles, host, options);
}

function isolatedHost(ts, options, root, rootFileSet, compilerLibRoot) {
  const isCompilerLib = (fileName) => {
    const resolved = path.resolve(fileName);
    return path.dirname(resolved) === compilerLibRoot && /^lib(?:\.[a-z0-9-]+)*\.d\.ts$/i.test(path.basename(resolved)) && regularFile(resolved);
  };
  const isAllowedFile = (fileName) => {
    const resolved = path.resolve(fileName);
    return rootFileSet.has(resolved) || isCompilerLib(resolved);
  };
  const host = ts.createCompilerHost(options, true);
  host.getSourceFileByPath = undefined;
  host.getCurrentDirectory = () => root;
  host.fileExists = isAllowedFile;
  host.readFile = (fileName) => {
    const resolved = path.resolve(fileName);
    if (!isAllowedFile(resolved)) return undefined;
    try {
      return fs.readFileSync(resolved, 'utf8');
    } catch {
      return undefined;
    }
  };
  host.getSourceFile = (fileName, languageVersion) => {
    const text = host.readFile(fileName);
    return text === undefined ? undefined : ts.createSourceFile(fileName, text, languageVersion, true);
  };
  host.directoryExists = (directoryName) => {
    const resolved = path.resolve(directoryName);
    return isWithin(root, resolved) || isWithin(compilerLibRoot, resolved);
  };
  host.getDirectories = () => [];
  host.realpath = (fileName) => path.resolve(fileName);

  function resolveLocalModule(moduleName, containingFile) {
    if (!moduleName.startsWith('./') && !moduleName.startsWith('../')) return undefined;
    const requested = path.resolve(path.dirname(containingFile), moduleName);
    if (!isWithin(root, requested)) return undefined;
    const candidates = path.extname(requested)
      ? [requested]
      : [
          `${requested}.ts`,
          `${requested}.tsx`,
          `${requested}.d.ts`,
          path.join(requested, 'index.ts'),
          path.join(requested, 'index.tsx'),
          path.join(requested, 'index.d.ts'),
        ];
    const resolvedFileName = candidates.find((candidate) => rootFileSet.has(path.resolve(candidate)));
    if (!resolvedFileName) return undefined;
    const normalized = path.resolve(resolvedFileName);
    let extension = ts.Extension.Ts;
    if (normalized.endsWith('.tsx')) extension = ts.Extension.Tsx;
    if (normalized.endsWith('.d.ts')) extension = ts.Extension.Dts;
    return { resolvedFileName: normalized, extension, isExternalLibraryImport: false };
  }

  host.resolveModuleNames = (moduleNames, containingFile) =>
    moduleNames.map((moduleName) => resolveLocalModule(moduleName, containingFile));
  host.resolveModuleNameLiterals = (moduleLiterals, containingFile) =>
    moduleLiterals.map((literal) => ({ resolvedModule: resolveLocalModule(literal.text, containingFile) }));
  host.resolveTypeReferenceDirectives = (typeReferenceNames) => typeReferenceNames.map(() => undefined);
  host.resolveTypeReferenceDirectiveReferences = (typeReferenceDirectives) =>
    typeReferenceDirectives.map(() => ({ resolvedTypeReferenceDirective: undefined }));

  return host;
}

function redundant(ts, checker, node) {
  if (!ts.isNonNullExpression(node) && !ts.isAsExpression(node) && !ts.isTypeAssertionExpression(node)) return false;
  if (node.type?.getText() === 'const') return false;
  const before = checker.getTypeAtLocation(node.expression);
  const uncertain = ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Never;
  return !(before.flags & uncertain) && before === checker.getTypeAtLocation(node);
}

function inspect(ts, mode, root, rootFiles, host, options) {
  const rootFileSet = new Set(rootFiles);
  const startedAt = performance.now();
  const program = ts.createProgram({ rootNames: rootFiles, options, host });
  const checker = program.getTypeChecker();
  const diagnostics = ts.getPreEmitDiagnostics(program);
  const candidates = [];
  for (const sourceFile of program.getSourceFiles()) {
    const absolutePath = path.resolve(sourceFile.fileName);
    if (!rootFileSet.has(absolutePath) || sourceFile.isDeclarationFile) continue;
    const relativePath = path.relative(root, absolutePath).split(path.sep).join('/');
    const visit = (node) => {
      if (redundant(ts, checker, node)) {
        candidates.push({
          path: relativePath,
          line: sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile)).line + 1,
          rule: 'typescript/redundant-assertion',
        });
      }
      ts.forEachChild(node, visit);
    };
    visit(sourceFile);
  }

  candidates.sort((left, right) => left.path.localeCompare(right.path) || left.line - right.line || left.rule.localeCompare(right.rule));
  const elapsedMs = Math.round((performance.now() - startedAt) * 100) / 100;
  const result = {
    compilerVersion: ts.version,
    mode,
    filesScanned: rootFiles.length,
    errors: diagnostics.filter((diagnostic) => diagnostic.category === ts.DiagnosticCategory.Error).length,
    elapsedMs,
    rssBytes: process.memoryUsage().rss,
    candidates,
  };
  process.stdout.write(`${JSON.stringify(result)}\n`);
}

try {
  main();
} catch (error) {
  fail(error && error.message ? error.message : String(error));
}
