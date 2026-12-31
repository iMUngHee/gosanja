// The control-flow outline of one definition (spec/snapshot.md, syntax.jsonl).

import ts from "typescript";
import { directivesOf } from "./directives.ts";
import { nodeRange, type IndexedDocument, type Range } from "./positions.ts";

export interface OutlineNode {
  k: "branch" | "arm" | "loop" | "exit" | "await" | "closure" | "call" | "jsx" | "opaque";
  detail?: string;
  range: Range;
  callee?: Range;
  tag?: Range;
  name?: Range;
  target?: Range;
  directives?: string[];
  children?: OutlineNode[];
}

const CONSTRUCTOR_SUFFIX = "#`<constructor>`().";

export interface OutlineInput {
  sf: ts.SourceFile;
  index: IndexedDocument;
  /** Nodes the outline stops at: nested declarations with a definition of their own. */
  owners: ReadonlySet<ts.Node>;
  /** The global symbols some admitted document of the index defines. */
  defined: ReadonlySet<string>;
}

/** The outline of `executable`, the body or initialiser of a definition. A function or arrow
 * given as the executable is the definition's own body, not a closure inside it. */
export function outlineOf(executable: ts.Node, input: OutlineInput): OutlineNode[] {
  if (ts.isFunctionLike(executable)) return functionOutline(executable, input);
  return nodes(executable, input);
}

// functionOutline reads a function's parameters, for their default values and those inside
// a destructuring pattern, in source order, and then its body: both lie in the function's
// extent, so a call in a default value is the function's.
function functionOutline(fn: ts.SignatureDeclaration, input: OutlineInput): OutlineNode[] {
  const parameters = fn.parameters.flatMap((parameter) => nodes(parameter, input));
  const body = "body" in fn ? fn.body : undefined;
  if (body === undefined) return parameters;
  return [...parameters, ...(ts.isBlock(body) ? children(body, input) : nodes(body, input))];
}

// nodes gives the outline nodes for `node` itself and, through it, for what it holds.
function nodes(node: ts.Node, input: OutlineInput): OutlineNode[] {
  // A decorator is a written fact of what it decorates, an attribute, not code of its outline.
  if (input.owners.has(node) || ts.isDecorator(node)) return [];
  const { sf } = input;
  const at = (
    k: OutlineNode["k"],
    detail: string | undefined,
    kids: OutlineNode[],
    of: ts.Node = node,
  ): OutlineNode => make(k, detail, nodeRange(sf, of), kids);

  if (ts.isIfStatement(node)) {
    const arms = [at("arm", "then", nodes(node.thenStatement, input), node.thenStatement)];
    if (node.elseStatement !== undefined) {
      arms.push(at("arm", "else", nodes(node.elseStatement, input), node.elseStatement));
    }
    return [at("branch", "if", [...nodes(node.expression, input), ...arms])];
  }
  if (ts.isSwitchStatement(node)) {
    const arms = node.caseBlock.clauses.map((clause) =>
      at("arm", ts.isCaseClause(clause) ? "case" : "default", children(clause, input), clause),
    );
    return [at("branch", "switch", [...nodes(node.expression, input), ...arms])];
  }
  if (ts.isTryStatement(node)) {
    const arms = [at("arm", "try", nodes(node.tryBlock, input), node.tryBlock)];
    if (node.catchClause !== undefined)
      arms.push(at("arm", "catch", children(node.catchClause, input), node.catchClause));
    if (node.finallyBlock !== undefined)
      arms.push(at("arm", "finally", nodes(node.finallyBlock, input), node.finallyBlock));
    return [at("branch", "try", arms)];
  }
  if (ts.isConditionalExpression(node)) {
    return [
      at("branch", "conditional", [
        ...nodes(node.condition, input),
        at("arm", "then", nodes(node.whenTrue, input), node.whenTrue),
        at("arm", "else", nodes(node.whenFalse, input), node.whenFalse),
      ]),
    ];
  }
  if (ts.isBinaryExpression(node)) {
    switch (node.operatorToken.kind) {
      case ts.SyntaxKind.AmpersandAmpersandToken:
      case ts.SyntaxKind.BarBarToken:
      case ts.SyntaxKind.QuestionQuestionToken:
      case ts.SyntaxKind.AmpersandAmpersandEqualsToken:
      case ts.SyntaxKind.BarBarEqualsToken:
      case ts.SyntaxKind.QuestionQuestionEqualsToken:
        return [
          at("branch", node.operatorToken.getText(sf), [
            ...nodes(node.left, input),
            at("arm", undefined, nodes(node.right, input), node.right),
          ]),
        ];
    }
  }
  const loop = loopDetail(node);
  if (loop !== undefined) return [at("loop", loop, children(node, input))];
  const exit = exitDetail(node);
  if (exit !== undefined) return [at("exit", exit, children(node, input))];
  if (ts.isAwaitExpression(node)) return [at("await", "await", children(node, input))];
  if (ts.isYieldExpression(node)) {
    return [
      at("await", node.asteriskToken !== undefined ? "yield*" : "yield", children(node, input)),
    ];
  }
  if (isFunctionLike(node)) {
    const closure = at("closure", undefined, children(node, input));
    const parent = node.parent;
    let name: ts.Node | undefined;
    if (ts.isFunctionDeclaration(node) && node.body !== undefined) {
      name = node.name;
    } else if (
      ts.isMethodDeclaration(node) &&
      ts.isObjectLiteralExpression(parent) &&
      !ts.isComputedPropertyName(node.name)
    ) {
      name = node.name;
    } else if (ts.isArrowFunction(node) || ts.isFunctionExpression(node)) {
      if (ts.isVariableDeclaration(parent) && ts.isIdentifier(parent.name)) {
        name = parent.name;
      } else if (ts.isPropertyAssignment(parent) && !ts.isComputedPropertyName(parent.name)) {
        name = parent.name;
      }
    }
    if (name !== undefined) closure.name = nodeRange(sf, name);
    const directives = directivesOf(node);
    if (directives !== undefined) closure.directives = directives;
    return [closure];
  }
  if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) {
    const tag = ts.isJsxElement(node) ? node.openingElement.tagName : node.tagName;
    // TypeScript treats names beginning with an ASCII lowercase letter or containing a
    // hyphen as intrinsic elements, even if there is a lexical binding of that name.
    if (ts.isIdentifier(tag) && !/^[a-z]|-/.test(tag.text)) {
      return [{ ...at("jsx", undefined, children(node, input)), tag: nodeRange(sf, tag) }];
    }
  }
  if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword) {
    return children(node, input);
  }
  if (
    ts.isCallExpression(node) ||
    ts.isNewExpression(node) ||
    ts.isTaggedTemplateExpression(node)
  ) {
    const call = at("call", undefined, children(node, input));
    const callee = calleeOf(node, input);
    if (callee !== undefined) call.callee = callee;
    return [call];
  }
  return children(node, input);
}

function children(node: ts.Node, input: OutlineInput): OutlineNode[] {
  const out: OutlineNode[] = [];
  ts.forEachChild(node, (child) => {
    // A generated list can hold more nodes than a call takes arguments.
    for (const node of nodes(child, input)) out.push(node);
  });
  return out;
}

function make(
  k: OutlineNode["k"],
  detail: string | undefined,
  range: Range,
  kids: OutlineNode[],
): OutlineNode {
  const node: OutlineNode = detail === undefined ? { k, range } : { k, detail, range };
  if (kids.length > 0) node.children = kids;
  return node;
}

function loopDetail(node: ts.Node): string | undefined {
  if (ts.isForStatement(node)) return "for";
  if (ts.isForInStatement(node)) return "for-in";
  if (ts.isForOfStatement(node)) return node.awaitModifier !== undefined ? "for-await" : "for-of";
  if (ts.isWhileStatement(node)) return "while";
  if (ts.isDoStatement(node)) return "do";
  return undefined;
}

function exitDetail(node: ts.Node): string | undefined {
  if (ts.isReturnStatement(node)) return "return";
  if (ts.isThrowStatement(node)) return "throw";
  if (ts.isBreakStatement(node)) return "break";
  if (ts.isContinueStatement(node)) return "continue";
  return undefined;
}

function isFunctionLike(node: ts.Node): boolean {
  return (
    ts.isFunctionDeclaration(node) ||
    ts.isFunctionExpression(node) ||
    ts.isArrowFunction(node) ||
    ts.isMethodDeclaration(node) ||
    ts.isGetAccessorDeclaration(node) ||
    ts.isSetAccessorDeclaration(node) ||
    ts.isConstructorDeclaration(node) ||
    ts.isClassStaticBlockDeclaration(node)
  );
}

// calleeOf gives the callee name token of a call, or nothing when the callee is not a name or
// the index cannot tell which declaration the name is.
function calleeOf(
  node: ts.CallExpression | ts.NewExpression | ts.TaggedTemplateExpression,
  input: OutlineInput,
): Range | undefined {
  const target = ts.isTaggedTemplateExpression(node) ? node.tag : node.expression;
  let name: ts.Node | undefined;
  if (ts.isIdentifier(target) || target.kind === ts.SyntaxKind.SuperKeyword) {
    name = target;
  } else if (ts.isPropertyAccessExpression(target)) {
    name = target.name;
  }
  if (name === undefined) return undefined;
  let range = nodeRange(input.sf, name);
  if (ts.isNewExpression(node)) {
    // An inherited constructor is indexed separately from the class being instantiated.
    const keyword = node.getFirstToken(input.sf);
    if (keyword !== undefined) {
      const site = nodeRange(input.sf, keyword);
      if (input.index.referencesAt(site).size > 0) range = site;
    }
  }
  const symbols = input.index.referencesAt(range);
  // A member written in an inline type has a local symbol. Beside a global one it is another
  // declaration the name can be, as in `Named & { go(): void }`.
  if (symbols.size > 1 || (symbols.size === 1 && input.index.refersToLocal(range))) {
    return undefined;
  }
  if (ts.isNewExpression(node) || target.kind === ts.SyntaxKind.SuperKeyword) {
    const [symbol] = symbols;
    if (symbol === undefined || symbol.endsWith("/")) return undefined;
    // Only a class value read by new can supply its own default constructor.
    // A type-only name can have the same SCIP suffix.
    if (ts.isNewExpression(node) && symbol.endsWith("#") && !input.index.readsValue(range))
      return undefined;
    if (!symbol.endsWith(CONSTRUCTOR_SUFFIX)) return range;
    // A constructor written after a modifier (`public constructor`) gets no definition from
    // scip-typescript, which looks its symbol up at its first token, the modifier, and finds none
    // (FileIndexer.js, 97 and 169). Where the index defines the class but not that constructor,
    // the call would name a key no entity has.
    const classSymbol = `${symbol.slice(0, -CONSTRUCTOR_SUFFIX.length)}#`;
    if (!input.defined.has(symbol) && input.defined.has(classSymbol)) return undefined;
  }
  return range;
}
