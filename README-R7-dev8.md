# R7-dev.8

- Targeted structural conflicts and directory listing failures trigger a full reconciliation of the staged snapshot. The active source is not modified.
- Targeted journal checkpoints advance to the captured pre-read end only after finalization, in the same transaction as completion. Later events remain eligible for replay.
- `volume_physical_stats` groups allocation by volume and file identity. Missing or inconsistent allocation is reported as unknown; unidentified entries are counted separately. This is not a guarantee of physical disk usage (compression, deduplication and unidentified links may affect it).
- Cross-directory stable IDs and USN rename pairing are NOT implemented in this revision. Existing full reconciliation remains the fallback for structural events.
- Python SQL/model and JavaScript tests passed; Rust/Windows/Qt compilation and live USN tests unavailable.
