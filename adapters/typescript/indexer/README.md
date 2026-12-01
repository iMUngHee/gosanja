# The scip-typescript pin

This adapter uses the published scip-typescript npm tarball with the patches in
`patches/`. `pin.json` records the upstream version, tarball integrity, the ordered
patches, the SHA-256 of every changed runtime file and the version the patched tool
reports in SCIP and snapshot manifests. The installed npm package keeps its upstream
version for lockfile resolution. The version inside `dist/package.json` distinguishes
the tool that actually emitted the index. The adapter passes admitted SCIP fields
through as bytes.

`node indexer/pin.ts apply`, run from `adapters/typescript` after `npm ci`, takes the
tarball from npm's offline cache, verifies it, applies the ordered patches to a temporary
copy, checks the results and installs the changed runtime files. Applying again repairs a
partial install. The launcher checks the installed patched files before indexing and
writes nothing to them. The repository gate runs the same install and explicit patch
command with install scripts disabled.

To update the pin, move the npm lock and the upstream version and integrity together.
Refresh the patches against the published tarball and update the SHA-256 of each patched
runtime file. Increase the Gosanja revision when changing the patch set of a version in
use. Run the gate and regenerate the TypeScript fixtures. The upstream files modified by
the patches are Apache-2.0 licensed.
