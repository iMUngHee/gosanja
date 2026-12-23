# Comparing Summary figures

Open each snapshot with the model, choose the same scope and reference
basis, and call `previous.compare(&current)`. The `Figure` values contain
both observations even when the capture or evidence is incompatible.
Derived cycle, growth and inventory lists are absent when the corresponding
model comparison is incompatible.

## Reference changes

`cycle_groups` matches components only when there is a shared file path
and each group overlaps just one group on the other side. A split or
merge retains the affected groups as unmatched on their own sides.
Components with no overlap are added or removed. Every side carries its
own cycle ID, tightest common directory and count so the cycle can be
opened in that snapshot with the original parent and reference basis.

`file_fan_in_growth` compares an identical file path eligible on both
sides. A file can grow from zero because a file with no incoming
observations has no ranking row. New files are listed in the inventory.
The order is descending increase in distinct depending files, then path.

Summary opens the same ordered pair in Compare. A cycle link carries the
selected side and its cycle ID. A directory change link carries the exact
directory endpoints and reference basis. Counts and paged rows come from the
same model projection in both screens. An aggregate directory direction may
have no single line in the displayed map. Its row still opens evidence
between the two named directories.

## Recorded inventory changes

File identity is its exact recorded path. The placed-definition inventory
uses primary definitions, the same rows as the snapshot's definition
count. A recorded SCIP symbol can match an equivalent row on the other
side when its identity is unique. A version-only change can match when
there is a single version for that package on each side and its scheme,
manager, package and descriptors are the same. Positional definitions
require the same file bytes and name span. Collision members require a
matched collision group, the same file path and the same definition kind.
In a file with the same bytes their name spans must match as well. In a
changed file each side must have exactly one member of that kind.
Unlike a structural diff, the inventory compares what each snapshot
recorded and does not hold back a file whose indexing reported a loss.
Unmatched rows are additions or removals under those rules. The model
does not infer moves or renames by similarity.

Each item is counted once, in its side's unique policy module when
available. An item belongs to the unassigned group if its side names
no module for the file and to the ambiguous group if more than one
module contains it. A group carries separate lists of adds and removals
with the file path and each definition's snapshot-local key. File and
definition inventories include test paths.

Operate on one `PageRequest` at a time with `ChangeRows::page`.
`total` counts the entire list regardless of the requested page.
Keep the relevant snapshot input with each link. A removed row cannot
be resolved against the current snapshot.
