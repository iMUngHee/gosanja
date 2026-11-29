// scip-typescript publishes no type declarations. The adapter uses one class of it, the rule
// that names a file's package, and declares only what it calls (dist/src/Packages.js and
// dist/src/ScipSymbol.js of the pinned 0.6.2).
declare module "@sourcegraph/scip-typescript/dist/src/Packages.js" {
  export class Packages {
    constructor(projectRoot: string);
    symbol(fileName: string): { readonly value: string };
  }
}
