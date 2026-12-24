# Changelog

## 0.6.0-alpha.2.13-r5
- Bounded parallel content duplicate verification, byte comparison after hashing.
- Per-volume indexed file totals and allocated-byte totals.
- Ctrl multi-selection and copy selected paths.
- Duplicate operation performance counters.
- CI/CD configuration included.

## 0.6.0-alpha.2.13-r4
- SQLite pool, background workers, prefetch and separate Treemap.

## 0.6.0-alpha.2.13-r6 (preview)
- Optional persistent SQLite scan queue with transactional checkpoints and resume.
- Absolute path exclusions in checkpoint mode; original rules required on resume.
- Full integrity check before replacing the active database.
- Existing parallel scanner remains available; checkpoint mode is single-threaded.
- No USN incremental update yet. Resume is not incremental refresh of a completed index.
- Windows compilation and GUI runtime remain unverified.

## R7-dev.1 preview
See R7-AUDIT.md for changes and limitations.

## R7-dev.4
- Parallel checkpoint metadata batches, USN reader CLI, persistent duplicate prefilter cache and QML syntax fix.

## R7-dev.5
- Conservative USN no-change fast path, selective checkpoint capture and full reconciliation fallback.
- Parallel directory enumeration and bounded advisory hash cache.

## R7-dev.6
- Durable incremental queue, bounded directory listing, USN parent FRN diagnostics.

## R7-dev.7
- Conservative USN targeted directory reconciliation, unique same-parent rename, depth-based rollup and tree validation.

## R7-dev.8

See README-R7-dev8.md.
