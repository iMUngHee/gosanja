# Snapshot bundles and attachments, 1.0

The [snapshot graph](snapshot.md) is the same eight files in a directory or in
a `.gj` bundle. The graph's `schema` continues to version those files.
The [source-set JSON Schema](schema/source-set.schema.json) and the
[bundle JSON Schema](schema/snapshot-bundle.schema.json) version their
respective declarations.

## Source set

`sources.json` declares the presence of the source set. It contains `format`
equal to `gosanja-snapshot-sources` and `schema` equal to `1.0`.
Every row of `files.jsonl` has an original when this declaration is present.

The original is the flat regular file named `source-` followed by the file
row's lowercase SHA-256 in hexadecimal. Rows with the same digest share an
original and must agree on its size. The payload is raw bytes, including
line endings. Its byte count and SHA-256 must match the file row. A source
named only by a gap has no original here. An original without a corresponding
file row, a missing original and an original without the declaration are
format errors.

`gosanja index` includes originals by default. It captures the file rows
through the rooted source reader and compares the captured bytes with the
engine's index-time digests and sizes. A changed, inaccessible or outside-root
file fails capture. The graph and capture assume a still source tree.
Sharing a sourceful export shares the exact indexed contents. Use
`index --without-sources` to omit the original contents.

The declaration is at most 4 KiB. One original is at most 32 MiB and
unique originals together are at most 768 MiB. Limits count raw bytes.
The viewer checks size and SHA-256 before exposing text. Its text view
requires UTF-8. Byte-oriented readers and exporters preserve other bytes.

## Structure attachment

The optional attachment consists of `structure.json`,
`structure-report.json`, and `gosanja.toml`. The
[attachment declaration](schema/structure-attachment.schema.json) is the
following exact UTF-8 bytes followed by LF.

```json
{"format":"gosanja-snapshot-structure","report-version":2}
```

The report is a revision-2 [structure check](structure.md) with one input
and a terminal LF. Any `inputs.previous` member is invalid in an attachment.
The policy is the exact regular UTF-8 TOML file used to evaluate the graph,
including comments and line endings. Writers use the same report as
`structure check` with the same graph and policy and without a previous
input. The attachment can carry any check status.

An attachment consumer verifies the declaration, the report schema, the
current `snapshot-id` against the eight graph files, and the `policy-id`
against the policy bytes. This validates form and input identity. Producer
trust is external to the attachment. The declaration is at most 4 KiB,
the policy at most 1 MiB, and the report at most 32 MiB. Archive admission
checks that the three members are either all present or all absent and
checks their lengths without reading bodies. Graph-only consumers can skip
them. Readers that use the attachment check its local headers and CRCs in
a bundle, and verify the attachment before using its evidence.

## ZIP envelope

The archive is a canonical single-disk ZIP32 profile with stored entries
(method 0). It contains only `bundle.json`, the eight graph files, and,
if declared, `sources.json` and exactly the source members above.
It can also contain the complete structure attachment. `bundle.json` holds exactly the following UTF-8 bytes with a final LF.

```json
{"format":"gosanja-snapshot-bundle","schema":"1.0"}
```

Local records start at byte zero, are contiguous, and appear in bytewise
name order. One central record for each local record follows in the same
order. The fixed 22-byte end record follows immediately. Names are the
literal admitted ASCII names. Empty files have records with size zero.
There are no encryption flags, descriptors, extra fields, comments,
directory entries, platform attributes, compression or trailing bytes.

Record fields use standard ZIP little-endian widths and signatures.
All fields not described below are zero. Both versions in a central
header and the local extraction version are 20. The DOS time is zero,
and the DOS date is 33 (1980-01-01). The local and central records
contain the same filename bytes, CRC-32 (IEEE), stored and original
lengths and name length. The central record stores the local header's
offset. Both entry count fields in the end record equal the central
record count. Its directory offset and length describe that directory
exactly. Readers verify a consumed member's local header against the
central record and verify its CRC before using its payload.
See the ZIP specification for the record field offsets.
https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT

A bundle is at most 1 GiB including headers. Its central directory
is at most 8 MiB, with at most 65,534 entries. One graph file is at most
128 MiB, and the eight together are at most 256 MiB. Descriptors are at most
4 KiB each. The source-set limits also apply. A reader checks lengths,
names, offsets and allocation limits before reading bodies.

## Compatibility and commands

Both profiles admit only explicitly implemented revisions and their
defined fields and names. Adding an optional member namespace to a
published bundle revision requires a new minor and an updated allowlist.
An older reader refuses
the unsupported minor. A changed interpretation of an existing field
or name requires a new major. New readers can explicitly implement
prior revisions.

```sh
gosanja index --root project --out snapshot
gosanja index --root project --bundle --out snapshot.gj
gosanja pack snapshot --out snapshot.gj
gosanja unpack snapshot.gj --out restored
```

Index reads `gosanja.toml` at the indexed root when present and puts the
structure attachment in the snapshot directory or bundle. A missing policy
omits it. Pack preserves an existing complete attachment after validating
it, or evaluates a bare `gosanja.toml` in the input directory. Use
`pack --config FILE` to attach a policy to a directory with none of the
three reserved members. Pack does not search its working directory for a
policy. Validate accepts a bare directory policy as a pack input and
validates complete attachments. Other partial attachments are refused.
Unpack verifies and restores the complete attachment.

Use `--without-structure-report` with index or pack to omit the policy and
report independently of originals. Index skips policy discovery with this
flag. Pack checks member names and regular-file status and skips all
three reserved members without reading them. Pack cannot combine
`--without-structure-report` with `--config`. A malformed selected policy
or invalid option combination exits 2. Input I/O, size limits and export
failures exit 3. A development reader from before the attachment was
added to bundle 1.0 can read an export made with
`--without-structure-report`.

Packing a valid canonical bundle's unpacked directory regenerates the
archive byte for byte. Pack accepts only regular files defined by the
contract. `pack --without-sources` omits the originals and their
declaration. A bundle file is published to a new name after construction
succeeds. For a filesystem that cannot install it without replacing an
existing file, export to a supported filesystem and copy the completed
file. Capture and export can require temporary space beside the
destination. `validate`, `diff` and `structure` admit bundles and
directories. Graph-only queries read graph members.

Open a local `.gj` in Snapshot through the file chooser or drop target.
A directory hosted at a static base URL can serve the source set beside
its graph so originals load on demand.
