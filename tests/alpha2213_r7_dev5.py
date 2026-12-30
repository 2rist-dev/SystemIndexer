from pathlib import Path
s=Path("gui/src/duplicates.rs").read_text(encoding="utf8")
assert "fingerprint_raw" in s and "HashMap" not in s
assert "equal(" in s and "fingerprint_raw" in s
q=Path("core/src/scan.rs").read_text(encoding="utf8")
assert "bounded" in q.lower() and "crossbeam_channel" in q
print("PASS duplicate verification and bounded scanner checks")
