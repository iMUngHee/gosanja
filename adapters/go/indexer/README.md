# Embedded scip-go

The Go adapter links scip-go 0.2.10 from this directory. The files in
`scip-go/` use the upstream module path, so the bridge can call its internal
index package. The adapter's `go.mod` resolves that module to this tree. The
upstream release and commit, Go module checksum, pristine source digest and
ordered patch digests are in `pin.json`.

The upstream project is at https://github.com/scip-code/scip-go. Its Apache-2.0
licence is in `scip-go/LICENSE`. The release contains no separate NOTICE.
The fingerprint file in `scip-go/internal/implementations/fingerprint/` is
copied upstream from gopls and carries the Go Authors' BSD licence in
`LICENSE-BSD`. The checked copy matches gopls v0.23.0.

`upstream-files.txt` selects production indexer sources and module files. The first patch adds the
bridge and its tests, gives the linked tool a patch-set version, and removes terminal progress and
CLI-specific environment and VCS discovery from the linked code. The second patch lets the caller
of the bridge supply the function that loads the packages. The third gives a field of a dependency
to the type that writes it when another type is declared as that one. The fourth gives a package
the declarations of each file as its extent there. The fifth compares a type only with
the interfaces that were type-checked against it, so that a package checked with and without its
tests counts once, and finds type arguments for generic ones. The selected release and the
adapter already use the same Go and dependency versions. The patched manifest keeps the libraries
used by the bridge.

Run `scripts/scip-go-pin.sh check` from any checkout directory by invoking the
path to that script. This reverses the patches in a temporary directory, checks
the pristine files and licences and verifies the Go adapter's resolved build
list. The check uses the adapter's module cache and needs no upstream scip-go
download. To reconstruct the patched tree in a new directory, run
`scripts/scip-go-pin.sh vendor <new-directory>`. This may download the upstream
release. Compare the result with `scip-go/` before replacing anything.

When updating the release, obtain the new module with `go mod download -json`,
record its release identity, select the production files, and generate the
pristine digest over the sorted file names and their SHA-256 hashes. Reapply
the tracked patches, include any changes required by the pinned Go formatter
in the patch stack, and update their digests and reported version. Update the
adapter's module requirement and match the linked library versions in both
manifests. Refresh the adapter module cache with `go mod download` if the build
list changes. Run the pin check, the Go gate and the Go fixture regeneration.
