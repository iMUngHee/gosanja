// The declarations that get a syntax row, the token each is anchored at, and the facts written
// on it: visibility, qualifiers, decorators and prologue directives.

import ts from "typescript";
import { directivesOf } from "./directives.ts";

/** A declaration that may get a row. */
export interface Candidate {
  node: ts.Node;
  /** The token the base defines the declaration at; for the module, the file, which the base
   * defines at its start. */
  anchor: ts.Node;
  /** The node whose extent is the row's body. */
  extent: ts.Node;
  /** The node an outline is read from, when the declaration has one. */
  executable?: ts.Node;
}

/** The declarations of `sf` that may get a row, in source order, the module itself first, whose
 * outline is the top-level code. Parameters, type parameters, members of object literals and
 * type literals, and nameless declarations are not among them (docs/adapters/typescript.md). */
export function candidates(sf: ts.SourceFile): Candidate[] {
  const found: Candidate[] = [{ node: sf, anchor: sf, extent: sf, executable: sf }];
  const visit = (node: ts.Node): void => {
    const candidate = candidateOf(node);
    if (candidate !== undefined) found.push(candidate);
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(sf, visit);
  return found;
}

function candidateOf(node: ts.Node): Candidate | undefined {
  if (ts.isObjectLiteralElement(node) && ts.isObjectLiteralExpression(node.parent))
    return undefined;
  if (ts.isConstructorDeclaration(node)) {
    const keyword = node
      .getChildren()
      .find((child) => child.kind === ts.SyntaxKind.ConstructorKeyword);
    if (keyword === undefined) return undefined;
    return withBody({ node, anchor: keyword, extent: node }, node.body);
  }
  if (ts.isVariableDeclaration(node)) {
    if (!ts.isIdentifier(node.name)) return undefined;
    const list = node.parent;
    const statement = ts.isVariableDeclarationList(list) ? list.parent : undefined;
    const single = ts.isVariableDeclarationList(list) && list.declarations.length === 1;
    const extent =
      statement !== undefined && ts.isVariableStatement(statement) && single ? statement : node;
    const candidate: Candidate = { node, anchor: node.name, extent };
    if (node.initializer !== undefined) candidate.executable = node.initializer;
    return candidate;
  }
  if (
    ts.isFunctionDeclaration(node) ||
    ts.isMethodDeclaration(node) ||
    ts.isGetAccessorDeclaration(node) ||
    ts.isSetAccessorDeclaration(node)
  ) {
    if (node.name === undefined || !named(node.name)) return undefined;
    return withBody({ node, anchor: node.name, extent: node }, node.body);
  }
  if (ts.isPropertyDeclaration(node)) {
    if (!named(node.name)) return undefined;
    const candidate: Candidate = { node, anchor: node.name, extent: node };
    if (node.initializer !== undefined) candidate.executable = node.initializer;
    return candidate;
  }
  if (
    ts.isClassDeclaration(node) ||
    ts.isClassExpression(node) ||
    ts.isEnumDeclaration(node) ||
    ts.isModuleDeclaration(node)
  ) {
    // What runs in the declaration outside its members' rows is its own: a class's heritage,
    // static blocks and the members the index gives no definition, a namespace's statements.
    if (node.name === undefined || !named(node.name)) return undefined;
    return { node, anchor: node.name, extent: node, executable: node };
  }
  if (ts.isEnumMember(node)) {
    if (!named(node.name)) return undefined;
    const candidate: Candidate = { node, anchor: node.name, extent: node };
    if (node.initializer !== undefined) candidate.executable = node.initializer;
    return candidate;
  }
  if (
    ts.isInterfaceDeclaration(node) ||
    ts.isTypeAliasDeclaration(node) ||
    // Members of an interface; a type literal's members are anonymous, like an object
    // literal's.
    ((ts.isPropertySignature(node) || ts.isMethodSignature(node)) &&
      ts.isInterfaceDeclaration(node.parent))
  ) {
    if (node.name === undefined || !named(node.name)) return undefined;
    return { node, anchor: node.name, extent: node };
  }
  return undefined;
}

// withBody makes a function-like declaration with a body its own executable, so that its
// outline reads its parameters' default values as well as its body.
function withBody(candidate: Candidate, body: ts.Node | undefined): Candidate {
  if (body !== undefined) candidate.executable = candidate.node;
  return candidate;
}

function named(name: ts.Node): boolean {
  return (
    ts.isIdentifier(name) ||
    ts.isPrivateIdentifier(name) ||
    ts.isStringLiteral(name) ||
    ts.isNumericLiteral(name)
  );
}

const VISIBILITY = new Set([
  ts.SyntaxKind.PublicKeyword,
  ts.SyntaxKind.PrivateKeyword,
  ts.SyntaxKind.ProtectedKeyword,
]);

const QUALIFIERS = new Map<ts.SyntaxKind, string>([
  [ts.SyntaxKind.DefaultKeyword, "default"],
  [ts.SyntaxKind.DeclareKeyword, "declare"],
  [ts.SyntaxKind.AbstractKeyword, "abstract"],
  [ts.SyntaxKind.StaticKeyword, "static"],
  [ts.SyntaxKind.AsyncKeyword, "async"],
  [ts.SyntaxKind.ReadonlyKeyword, "readonly"],
  [ts.SyntaxKind.OverrideKeyword, "override"],
  [ts.SyntaxKind.AccessorKeyword, "accessor"],
  [ts.SyntaxKind.ConstKeyword, "const"],
]);

export interface Facts {
  visibility?: string;
  qualifiers?: string[];
  attributes?: string[];
  directives?: string[];
}

/** The written facts of a candidate, each in source order. */
export function factsOf(candidate: Candidate): Facts {
  const node = candidate.node;
  // A variable's modifiers are on its statement.
  const owner =
    ts.isVariableDeclaration(node) && ts.isVariableStatement(node.parent.parent)
      ? node.parent.parent
      : node;
  const modifiers = ts.canHaveModifiers(owner) ? (ts.getModifiers(owner) ?? []) : [];
  const facts: Facts = {};
  const written = modifiers.find((modifier) => VISIBILITY.has(modifier.kind));
  if (written !== undefined) {
    facts.visibility = written.getText();
  } else if (modifiers.some((modifier) => modifier.kind === ts.SyntaxKind.ExportKeyword)) {
    facts.visibility = "export";
  }
  const qualifiers: string[] = [];
  for (const modifier of modifiers) {
    const word = QUALIFIERS.get(modifier.kind);
    if (word !== undefined) qualifiers.push(word);
  }
  if (ts.isGetAccessorDeclaration(node)) qualifiers.push("get");
  if (ts.isSetAccessorDeclaration(node)) qualifiers.push("set");
  if (ts.isVariableDeclaration(node) && ts.isVariableDeclarationList(node.parent)) {
    const flags = node.parent.flags;
    qualifiers.push(
      // AwaitUsing is the Const and Using bits together, so it is tested first.
      (flags & ts.NodeFlags.AwaitUsing) === ts.NodeFlags.AwaitUsing
        ? "await using"
        : flags & ts.NodeFlags.Using
          ? "using"
          : flags & ts.NodeFlags.Const
            ? "const"
            : flags & ts.NodeFlags.Let
              ? "let"
              : "var",
    );
  }
  if (
    (ts.isFunctionDeclaration(node) || ts.isMethodDeclaration(node)) &&
    node.asteriskToken !== undefined
  ) {
    qualifiers.push("*");
  }
  if (qualifiers.length > 0) facts.qualifiers = qualifiers;
  const decorators = ts.canHaveDecorators(node) ? (ts.getDecorators(node) ?? []) : [];
  const attributes = decorators.flatMap((decorator) => {
    const name = decoratorName(decorator.expression);
    return name === undefined ? [] : [name];
  });
  if (attributes.length > 0) facts.attributes = attributes;
  const directives = directivesOf(candidate.executable ?? node);
  if (directives !== undefined) facts.directives = directives;
  return facts;
}

// decoratorName gives `memo` for `@memo` and `@memo(x)`, `ns.memo` for `@ns.memo(x)`, and
// nothing for any other expression.
function decoratorName(expression: ts.Expression): string | undefined {
  const target = ts.isCallExpression(expression) ? expression.expression : expression;
  const parts: string[] = [];
  let current: ts.Expression = target;
  while (ts.isPropertyAccessExpression(current)) {
    if (!ts.isIdentifier(current.name)) return undefined;
    parts.unshift(current.name.text);
    current = current.expression;
  }
  if (!ts.isIdentifier(current)) return undefined;
  parts.unshift(current.text);
  return parts.join(".");
}
