import ts from "typescript";

/** The leading bare string statements in a file or function body, in source order. */
export function directivesOf(node: ts.Node): string[] | undefined {
  // The value of a JSON file can be a string.
  if (ts.isSourceFile(node) && node.fileName.endsWith(".json")) return undefined;
  const body = ts.isFunctionLike(node) && "body" in node ? node.body : undefined;
  const statements = ts.isSourceFile(node)
    ? node.statements
    : body !== undefined && ts.isBlock(body)
      ? body.statements
      : undefined;
  const directives: string[] = [];
  for (const statement of statements ?? []) {
    if (!ts.isExpressionStatement(statement) || !ts.isStringLiteral(statement.expression)) break;
    // Preserve the spelling between the delimiters, including any escape sequences.
    directives.push(statement.expression.getText().slice(1, -1));
  }
  return directives.length > 0 ? directives : undefined;
}
