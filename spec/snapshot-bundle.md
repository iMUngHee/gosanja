# Snapshot bundles and attachments, 1.0 and 1.1

The ordinary snapshot envelope is 1.0 and carries snapshot 0.11 or 0.9. The composite
snapshot envelope is 1.1 and carries snapshot 0.12 or 0.10. Both retain the same
member names, ZIP layout, limits, digests and source-set 1.0 declaration.
The canonical `bundle.json` changes only its `schema` value.

An ordinary side declares optional structure evidence as `report-version: 2`
and carries a wire 2 report. A composite side declares `report-version: 3`
and carries a wire 3 report. Either side declares `report-version: 4` and
carries a wire 4 report when its policy has a rule of the kind `no-cycles`.
Readers check the descriptor and exact report revision against each other and
against that side's snapshot schema before trusting the graph and policy
bindings. A reader that does not know revision 4 refuses the attachment.

Comparison envelope 1.0 requires two ordinary snapshots and diff 0.12. Comparison
envelope 1.1 requires at least one composite snapshot and diff 0.13. The canonical
comparison descriptor changes only its `schema` value. Each attachment
follows its own side's graph profile. Verification rederives the diff with
the declared profile and compares the exact bytes. An invalid combination
is rejected even when the member digests match.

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

The number is the `format-version` of the report: 2 for an ordinary snapshot,
3 for a composite one and 4 for a policy with a `no-cycles` rule. The report
is a [structure check](structure.md) of that revision with one input and a
terminal LF. Any `inputs.previous` member is invalid in an attachment.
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
(method 0). This version defines a snapshot profile and a comparison
profile. A snapshot ZIP contains `bundle.json`, the eight graph files,
and, if declared, `sources.json` and exactly its source members. It
can also contain the complete structure attachment.
`bundle.json` holds exactly the following UTF-8 bytes with a final LF.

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

## Comparison profile

A comparison is the second ZIP profile of bundle schema 1.0. It uses
`comparison.json` as its first member and declares format
`gosanja-comparison-bundle`. The
[comparison declaration schema](schema/comparison-bundle.schema.json)
requires `format`, `schema`, `old-snapshot-id`, `new-snapshot-id` and
`diff-id`. Its canonical form writes those exact fields in that order
as compact UTF-8 JSON followed by LF. IDs are `sha256:` followed by 64
lowercase hexadecimal digits. Use the graph framing in
[structure report inputs](structure.md#inputs) for snapshot IDs. For
the diff ID use the same name, presence and byte-length framing with
each of the five required [diff files](diff.md) in its specification
order. Feed the logical filenames into these hashes. Equal snapshot
IDs are valid for a comparison of a graph with itself.

The physical member names are restricted to the following set.

| Members | Content |
| --- | --- |
| `comparison.json` | The comparison declaration. |
| `old-` and `new-` plus the eight graph filenames per side | The old and new snapshots, respectively. |
| `old-sources.json`, `new-sources.json` | The original source-set declaration for each side that carries one. |
| `old-` and `new-` plus each name in the structure triplet | The complete structure attachment for each side that carries one. |
| `diff-` plus each of the five diff filenames | The diff of the ordered old and new snapshots. |
| `source-<sha256>` | Exactly the union of source members declared by the two sides. |

All local and central names are flat. Use the same canonical ZIP records,
sorting, local-header and CRC validation as snapshot ZIPs. A comparison
is at most 1 GiB including headers. The same ZIP entry count and central
directory limits apply. Each graph and the diff independently have a
128 MiB per-table limit and a 256 MiB aggregate. Declare comparisons in
at most 4 KiB. Source-set and structure limits apply to each side. The
unique source pool is also at most 768 MiB. Admission checks the required
members, per-side all-or-none structure triplets and byte limits before
loading bodies.

A side declares originals exactly as a single snapshot does. Resolve
the required digests from that side's graph and declaration. A shared
payload occupies one ZIP member, and all declaring rows must have the
same size. Readers verify exact size and SHA-256. A side without its
source declaration exposes none of the pool. Writers verify the bytes
of every declaring input, including both copies of an original shared
by two independently supplied snapshots. Unpack restores a separate
copy for each declaring side. Each structure attachment is verified
against its own side by the rules above.

Transport verification checks both graph IDs, the diff ID and the
verified source and structure payloads. Native Gosanja additionally
recomputes the diff under the diff 0.12 comparator on the exact ordered
graph bytes carried by this profile. Both graphs pass the usual
single-scope diff admission. For a supplied diff, require a valid
manifest with `tool.name` equal to `gosanja` and compare the five
canonical files after using only its recorded `tool.version` in the
recomputed manifest. The ordinary comparator handles differing
recorded layers and provenance through `not_compared` and side
metadata. If the content fails derivation with matching hashes,
regenerate it using `gosanja diff OLD NEW --bundle`. Transport hashes
alone establish the identity of the carried bytes. The commit evidence
format has its own filename-and-hash list. Once published, readers of
profile 1.0 retain its verification rules for existing canonical diffs.
Incompatible new graph, diff or comparison derivation rules require
a new profile revision.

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

### Comparison commands

```sh
gosanja diff old-snapshot new-snapshot --bundle --out comparison.gj
gosanja validate comparison.gj
gosanja unpack comparison.gj --out restored
gosanja pack --comparison restored --out repacked.gj
```

The bundled diff command accepts two individual snapshot directories or
snapshot ZIP files and calculates the diff it writes. Directory inputs
must contain regular recognized members with complete attachments and
declared source sets. To attach a bare policy, first pack that snapshot
separately. Unbundled diff continues to read only the two graph inputs.
Ordinary snapshot commands refuse a comparison as a stand-in for one
side. Validate checks a comparison without checkout roots and refuses
`--root` for a comparison.

Unpack admits the container and declaration, then checks the destination
before loading comparison component bodies. It restores exactly the
`old`, `new` and `diff` directories with their member bytes and requires
an absent or empty destination. With `--comparison`, pack expects
exactly those three component directories and preserves the supplied
matching canonical diff. Pack refuses snapshot-specific policy or
capture options in this mode. A later pack reproduces the canonical
comparison ZIP byte for byte.

Bundle writers require a fresh output filename and refuse overlaps or
existing filenames before reading comparison data. Usage, wrong input
kind, unsupported version, or destination refusals exit 2. Invalid or
unreadable input and write failures exit 3 for write and unpack.
Validate exits 1 for invalid admitted comparison payloads and 3 for
metadata or I/O failures before admission. A failed stage leaves the
existing destination intact. If a comparison exceeds the aggregate
archive limit, use three directories or pack the two snapshots without
originals before exporting a comparison.

Open a local `.gj` in Snapshot through the file chooser or drop target.
A directory hosted at a static base URL can serve the source set beside
its graph so originals load on demand.
