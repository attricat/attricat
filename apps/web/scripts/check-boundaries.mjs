import { globSync, readFileSync } from 'node:fs';
import { dirname, resolve, relative, sep } from 'node:path';
import ts from 'typescript';

// Track direct feature dependencies, not runtime module cycles. Include types,
// re-exports and lazy imports: none should couple domain code to a screen.
const src = resolve(import.meta.dirname, '../src');
// Existing two-way dependencies. Keep this explicit so removing one closes
// the boundary, rather than freeing up a slot for a different pair.
const existingPairs = new Set([
  'agents ↔ records',
  'blueprints ↔ definition-editor',
  'blueprints ↔ explorer',
  'blueprints ↔ extensions',
  'blueprints ↔ records',
  'blueprints ↔ rules',
  'blueprints ↔ views',
  'blueprints ↔ visual-editor',
  'explorer ↔ records',
  'explorer ↔ saved-views',
  'explorer ↔ views',
  'extension-exports ↔ extension-failures',
  'extension-exports ↔ extensions',
  'extension-failures ↔ extension-runs',
  'extension-failures ↔ extensions',
  'extension-runs ↔ extensions',
  'extension-webhooks ↔ extensions',
  'extensions ↔ inspector',
  'extensions ↔ records',
  'extensions ↔ views',
  'files ↔ records',
  'principals ↔ records',
  'principals ↔ views',
  'record-comments ↔ records',
  'records ↔ reusable-attributes',
  'records ↔ rules',
  'records ↔ tag-colors',
  'records ↔ views',
  'records ↔ workspace',
  'rules ↔ views',
]);
const edges = new Map();
const violations = [];
for (const file of globSync('{features,domain}/**/*.{ts,tsx}', { cwd: src })) {
  if (/\.test\.tsx?$/.test(file)) continue;
  const [layer, owner] = file.split(sep);
  const path = resolve(src, file);
  const source = ts.createSourceFile(
    file,
    readFileSync(path, 'utf8'),
    ts.ScriptTarget.Latest,
  );
  const visit = (node) => {
    const specifier =
      ts.isImportDeclaration(node) || ts.isExportDeclaration(node)
        ? node.moduleSpecifier
        : ts.isCallExpression(node) &&
            node.expression.kind === ts.SyntaxKind.ImportKeyword
          ? node.arguments[0]
          : undefined;
    if (specifier && ts.isStringLiteral(specifier)) {
      const target = specifier.text;
      const [area, feature] = relative(
        src,
        resolve(dirname(path), target),
      ).split(sep);
      if (layer === 'domain') {
        const jsonHelper = area === 'api' && feature === 'jsonObject';
        if (!target.startsWith('.') || (area !== 'domain' && !jsonHelper))
          violations.push(`${file} → ${target}`);
      } else if (
        target.startsWith('.') &&
        area === 'features' &&
        feature !== owner
      ) {
        if (owner === 'records' && feature === 'visual-editor')
          violations.push(`${file} → ${target}`);
        if (!edges.has(owner)) edges.set(owner, new Set());
        edges.get(owner).add(feature);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
}
const pairs = new Set();
for (const [owner, targets] of edges) {
  for (const target of targets) {
    if (owner < target && edges.get(target)?.has(owner))
      pairs.add(`${owner} ↔ ${target}`);
  }
}
for (const pair of pairs) {
  if (!existingPairs.has(pair))
    violations.push(`New bidirectional dependency: ${pair}`);
}
for (const pair of existingPairs) {
  if (!pairs.has(pair))
    violations.push(`Remove resolved pair from check-boundaries.mjs: ${pair}`);
}
console.log(
  `Checked ${edges.size} importing features, ${pairs.size} bidirectional pairs.`,
);
if (violations.length)
  throw new Error(`Frontend boundary violations:\n${violations.join('\n')}`);
