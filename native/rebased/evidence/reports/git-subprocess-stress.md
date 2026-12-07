# Git subprocess stress test

Status: MEASURED on Windows. The 20 MB single subprocess tree budget does not hold for pack operations.

| Field | Value |
|---|---|
| Date | 2026-12-07 |
| Machine | Windows 10.0.26300, x64 |
| Git | `2.56.1.windows.1` |
| Probe | `probe sample --pid N --interval-ms 10 --duration-ms N --out FILE --tree` |
| Fixture | 20,006 objects, 20.89 MiB pack |
| Fixture content | 2 blobs of 20 MiB and 20,000 blobs of 1 KiB |
| Fixture builder | `git fast-import`, seed 1234, author date 1700000000 |

The app did not run during these tests, so the numbers below cover the Git process tree only. Guide section 8.1 counts the whole application tree.

## Results

| Scenario | Command | Max single process peak | Tree peak, sum of peaks | Processes |
|---|---|---:|---:|---:|
| Pack | `git repack -a -d -f --window=250 --depth=50` | 124,911,616 | 150,691,840 | 4 |
| Index pack | `git clone --bare --no-local` | 34,525,184 | 111,886,336 | 7 |
| Pack, bounded | the pack command with `-c pack.windowMemory=32m -c pack.threads=1` | 35,012,608 | 60,633,088 | 4 |
| Merge, 20,000 conflicting files | `git merge side --no-edit` | 145,170,432 | 162,787,328 | 4 |
| Merge, 5,000 conflicting files | same | 85,135,360 | 103,411,712 | 3 |
| Merge, 10,000 conflicting files | same | 90,152,960 | 107,778,048 | 3 |

`pack-objects` holds the peak in the pack scenarios. `index-pack` holds the peak in the clone scenario.

## Budget conclusion

| Budget | Limit | Result |
|---|---|---|
| Single subprocess tree | <= 64,000,000 bytes | holds for a bounded pack: 60,633,088 bytes. This is a report target for pack commands. |
| App controlled subprocesses | <= 64,000,000 bytes | a report target. The product keeps the original Git arguments. |
| Whole process tree | < 240,000,000 bytes | holds for the Git tree alone in the pack and index runs. Merge reaches 162,787,328 bytes at 20,000 conflicts. |

## Merge data

| Conflicts | Max single process | Tree peak | Tree plus 90 MB UI |
|---|---:|---:|---:|
| 5,000 | 85,135,360 | 103,411,712 | 193,411,712 |
| 10,000 | 90,152,960 | 107,778,048 | 197,778,048 |
| 20,000 | 145,170,432 | 162,787,328 | 252,787,328 |

The original product has no conflict count limit. No `MAX_CONFLICTS` identifier and no "too many conflicts" message exists in `plugins/git4idea` or `platform`. The Rust version matches that behavior: a merge has no conflict limit and the memory figure is reported only.

Memory is a reported target, not a release gate. Guide section 1.3 holds the rule. The 64 MB subprocess line is a report target for pack commands.

The 20 MB single tree limit cannot hold for a pack. `pack.threads=1` and `pack.windowMemory=32m` cut the single process peak from 124,911,616 to 35,012,608 bytes. That run is a measurement only. The product keeps the original Git arguments, because the original does not change them.

## Sampling cadence

Under full CPU and disk load the sample interval had a mean of 11.9 ms and a p95 of 26.4 ms. Every raw sample records its actual interval. The 10 ms target holds on an idle machine.

## Reproduce

1. Build the fixture stream with 2 blobs of 20 MiB and 20,000 blobs of 1 KiB.
2. `git init -b main`, then `git fast-import < stream`.
3. Start the command through `Start-Process` and record its pid.
4. Run `probe.exe sample --pid <pid> --interval-ms 10 --duration-ms 25000 --tree`.
5. Report `max_process_peak_working_set_bytes` and `tree_peak_working_set_sum_bytes` over the samples.
