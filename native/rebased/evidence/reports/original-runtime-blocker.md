# Original runtime blocker

Date: 2026-12-07 (Asia/Shanghai).

Host: Linux engineering box, sparse checkout of `Orca121/rivet`.

## Attempt / constraint

Building or launching the original Rebased (IntelliJ-based) IDE is not available in this environment:

- Sparse checkout excludes the vast majority of the IntelliJ tree by design.
- A previous unfiltered `git fetch` of the full history was killed after attempting to pack millions of objects.
- No runnable original IDE binary is present on this host.

## Consequence for M0

Under the 2026-12-07 guide, original P0/P4 baselines are required only when this environment can record them. Here they cannot. Work item 7 stays `blocked` with this note. Do not invent baseline numbers.
