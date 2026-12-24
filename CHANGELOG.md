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
