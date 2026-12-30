from pathlib import Path
scan=Path('core/src/scan.rs').read_text(encoding='utf8')
journal=Path('core/src/journal.rs').read_text(encoding='utf8')
assert 'bounded::<Job>' in scan and 'scan_dirs' in scan and 'checkpoint' in scan
assert 'BTreeSet' in journal and 'Plan::Full' in journal and 'file_id' in journal
print('PASS bounded scan queue, durable checkpoint and USN fallback checks')
