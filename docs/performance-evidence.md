# Initial indexed-query performance evidence

These are recorded observations, not throughput targets or performance claims.
Captured from [GitHub Actions run 38618365838](https://github.com/moritzbrantner/search-engine/actions/runs/38618365838)
on exact source revision `ca9984b9e6ffb717f59cd18b56ad53f5db481687`
(2026-10-14), before this evidence-only documentation change.

## Method

- Command: `cargo run --locked --example bench_indexed` (dev/debug profile).
- Host reported Linux x86-64, GitHub-hosted `ubuntu-latest`.
- Workload: deterministic mixed keyword/path/numeric file projections;
  query requires a unique file path and minimum width.
- Scenarios: 100, 1,000 and 5,000 source records, one cold index build
  followed by one reference query and one indexed query per scenario.
- Times are monotonic elapsed wall-clock nanoseconds from `Instant`,
  including query collector/materialization costs. No warm-up,
  repeated samples, hardware pinning or controlled-runner baseline.
- Candidate counter counts index-posting candidate documents materialized,
  not all Tantivy internal CPU work, memory, or all traversed posting entries.

| Indexed records | Index build (ns) | Reference query (ns) | Tantivy query (ns) | Indexed candidates |
|---:|---:|---:|---:|---:|
| 100 | 67,584,045 | 29,696 | 487,494 | 1 |
| 1,000 | 181,023,743 | 286,177 | 1,788,114 | 1 |
| 5,000 | 552,703,045 | 1,745,134 | 7,469,062 | 1 |

## Interpretation and next checks

The indexed retrieval path produced the same result as the independent
O(n) oracle and only materialized one candidate on each selective query.
On these small, debug-build workloads, Tantivy query time nevertheless
exceeded the reference oracle. Do **not** claim a speedup or use these
shared-runner timings as a blocking latency gate. Candidate work is
guarded separately by the deterministic selective-query integration test.

To make latency comparisons meaningful, repeat cold and warm queries in
release mode on controlled hardware, record compiler/CPU/tool versions,
and sample larger and unselective workloads. Keep microsecond timing and
candidate-count metrics distinct.

## Consumer projections v1

The two cases use committed consumer test records. Neither reads user files.

- [Document Search filesystem test](https://github.com/moritzbrantner/document-search/blob/db9f9d93e05791b3867d890cb0f35658345c0418/src/test/filesystemCorpus.test.ts#L143-L158)
  supplies four supported paths, original UTF-8 byte lengths and short text
  projections. At 74 bytes or more, either a case-insensitive substring or
  the nested HTML path must match. Sorting by size keeps both copies of the
  notes in ID order. The pantry file misses. The HTML page survives mutation.
- [Media Similarity filter test](https://github.com/moritzbrantner/media-similarity/blob/33529590e0b1da660aad4bb30ac729a89461b489/backend/tests/recognition_e2e.rs#L256-L299)
  supplies three 80 × 40 static images, their filenames, source types, byte
  lengths, OCR text and capture time converted from UTC to milliseconds.
  Equal capture times exercise the ID tie-break. All three pass the dimension,
  type, capture and OCR filters. The source facet separates local and S3
  records. Only `wrong-person` remains a hit after mutation.

The shared runner withdraws text from the first record and deletes the
second. It checks full stored projections, hit revisions, independently
specified order and keyword counts. On reopen and after rebuilding without
the deleted row, both providers reject the stale write and agree on the
record missing text. Only Tantivy persists state. ReferenceIndex remains
in memory throughout. The original CLI without a workload argument still
runs the larger synthetic comparison.

### Measurement scope

At revision `906547e56f8cc59c858add6c2bf7563ffe754eb5`, run the
[release commands](../README.md#consumer-fixture-checks) on Linux x86-64
with rustc 1.100.1, Tantivy 0.27.0 and an AMD Ryzen 7 5700X. Each process
opens an empty temporary directory and commits one batch. After validation,
100 paired queries run reference first, without facets on either timed
path. The p95 is the 95th sorted observation. The maximum candidate count
covers materialized records. A separate match-all query measures broad
work. Startup, commits, warm-cache reopen and rebuild are individual
wall-clock observations. Disk is the sum of regular file lengths after
closing the rebuilt index. GNU time reports whole-process peak RSS,
including both providers. This does not isolate Tantivy allocations.

### Observations on 2026-12-21

| Workload | Rows | Reference p95 / max (ns) | Tantivy p95 / max (ns) | Candidates / match-all | Index bytes | Peak RSS (KiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Document Search | 4 | 1,423 / 1,824 | 37,461 / 50,735 | 3 / 4 | 11,509 | 29,368 |
| Media Similarity | 3 | 1,152 / 1,984 | 36,719 / 42,530 | 3 / 3 | 13,987 | 29,128 |

| Workload | Empty open (ms) | Batch (ms) | Update (ms) | Delete (ms) | Reopen (ms) | Rebuild (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Document Search | 1,082.47 | 6,610.84 | 2,907.86 | 602.33 | 1.09 | 989.62 |
| Media Similarity | 129.71 | 1,796.93 | 1,488.64 | 1,385.20 | 1.07 | 1,538.54 |

The host used a shared ext4 volume and showed I/O pressure immediately
after the run. The single write samples varied by seconds. They cannot
establish a latency budget or isolate indexing CPU cost. Repeated builds
on a controlled volume are needed for an indexing p95. Query rates on
these tiny fixtures favor scanning. Media filters visited every record,
and the document filter avoided only one. Neither case establishes a
production crossover or bounds internal posting-list work.

For Document Search this covers lexical containment and metadata only.
Language analysis, hybrid ranking and permission checks remain with the
consumer. For Media Similarity this covers typed filtering and OCR
containment. Vector retrieval, person matching and similarity scores stay
outside this comparison. Both applications retain their existing defaults.
To return to synthetic measurements omit the argument. Each invocation
discards its private derived index on exit.
