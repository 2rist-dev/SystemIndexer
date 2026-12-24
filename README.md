# SystemIndexer 0.5
Windows x64, Rust + Qt Quick. Build.cmd or PowerShell Build.ps1. Qt auto-detection includes G:\ST TOOLS\Poligon_Eco\.local\qt-6.12.1. Existing SQLite databases are opened read-only. Scan creates a new database using the existing CLI; no overwrite, cancellation or percentage progress. Tree calculates recursive logical sizes; map is a one-level proportional strip for the current page, not a squarified treemap. Database discovery checks executable and project directories only; multiple matches require manual selection. Search supports Unicode lowercase name, suffix, minimum MiB and type. Journal shows current session messages and indexed filesystem errors. Windows GUI compilation/runtime not tested in this environment. SQL tests: tests/v05-real.txt. Old check_sql.py is superseded by check_v05.py for this version.

## 0.6.0-alpha.1
Russian UI, persisted light/dark theme, back/forward/root navigation, full indexed paths, maximum size and path filters, executable-name tool inventory, SQLite quick_check and optional index optimization. Optimization writes only indexes/statistics; normal browsing is read-only. Back up the database before optimization. Tool inventory does not execute binaries or verify versions. Windows compilation and GUI rendering not verified in this environment. Existing scan engine unchanged. Build.ps1 uses the existing Qt SDK.

## 0.6.0-alpha.2
Parallel Rust scanner: 2–16 workers share a directory/file queue across roots; bounded result channel, single SQLite writer, commits every 4096 records or one second. GUI launches scanner with a private temporary control directory; pause/resume/cancel via marker files, periodic aggregate progress. Cancel retains partial database marked cancelled; no automatic resume after exit. Pause is cooperative, not immediate during filesystem calls. Drive selection enumerates accessible drive letters; blank roots retain all-volume behavior. Existing Qt Settings stores the last database; explorer shows current directory ID. No MFT replay. Queue of pending paths is not bounded. No actual Rust or QML compiler available here; SQL regression and Python SQLite batch proxy only. Windows runtime and scanner throughput unverified.

## alpha.2.2 stabilization
- Fixed E0716, removed unused legacy scanner. Data directory relative to dist parent, new timestamped database path, persistent diagnostic.log. Existing databases are never intentionally overwritten.
- SQL read deadline 35 s via progress handler, UI watchdog 45 s (not for scan). Watchdog can detach a blocked worker; OS-level I/O cannot be forcibly interrupted. Scan and read indicators distinguished; scan/settings pages accessible during reads, starting a scan still waits for active query.
- Explicit field, text area and checkbox palettes. Windows visual QA and Rust/Qt compilation not available in this environment.
- Real database SQL tests: tests/alpha222-real.txt. No database included in archive.


## alpha.2.3
Размеры отображаются как Байт, КБ, МБ, ГБ, ТБ, ПБ, ЭБ. Основание 1024 сохранено, включая фильтры МБ. SQLite не изменяется.

## alpha.2.5
Full-directory map, zoom, breadcrumbs, path input, name/size sorting, name column resize, copy path menu. No expandable tree or nested map yet. Windows build untested. Full map loads all direct children into memory.

## alpha.2.6
Debounced background search (280 ms), latest pending query, bounded forward list buffer (1200), manual previous batch, context navigation, themed scrollbars and controls. Map zoom expands vertically. No Windows build or QML runtime verification available. MFT/USN and nested tree are not implemented in this update.

## alpha.2.8
Mouse wheel flick, shared context menu, native Explorer action, row tooltip, queued page navigation, cached SQLite parent lookup and tree paging from existing map data. Windows GUI build and runtime not verified. Existing database unchanged.

Hotfix: close ListView before footer RowLayout; fixes reported EOF Expected token }. Qt compilation not verified here.

alpha.2.8: new scans store directory totals; old databases use recursive fallback. Qt compilation not available here.

## alpha.2.9
Scoped recursive explorer search, wildcard and extension filters. Single Data/index.sqlite; migration copies latest completed legacy index. Rescan stages a replacement. Windows build and replacement behavior not runtime tested.

## alpha.2.10 (partial performance update)
Read cancellation via SQLite progress callback, bounded directory SQL pages, backward buffer prepend, earlier prefetch, request latency display. Treemap now represents buffered rows, not the entire directory. Tabs, expandable tree, full nested Treemap and persistent section cache are not implemented. Rust/Qt build and GUI runtime not tested in this environment.

## alpha.2.11
Explorer: resolve parent path once per page; suppress synchronous per-page log writes; avoid map rebuild on appended pages and hidden views; allow cancellation on folder entry. Map remains first page only. Windows build unverified.

## alpha.2.12
Release Windows GUI subsystem, explicit Basic controls, explicit settings INI location, per-request bounded path cache for searches, reduced scan progress polling. Qt warnings are not redirected to a file by this release; existing application diagnostic log remains. Windows compilation and visual checks unavailable here. Synthetic path-cache test in tests/alpha2212.py.

## Logger hotfix
Qt message handler, Rust panic hook, GUI diagnostics and scan subprocess output are written to Data/logs/system-indexer.log. Rotation at 5 MiB retains one previous file. Existing diagnostic.log remains compatible. Release GUI has no console. Scan output is recorded after the subprocess exits. Qt/Rust compilation not verified in this environment.

## alpha.2.13 (partial implementation)
MSVC flags and Rust cancel_read fix; SQL directory sort by name, size, mtime; direct-child kind, extension and size filters; saved sort and folder-first setting; map top 200 independent of list pagination (same worker); query timings in log. Recursive folder search retains its old behavior. No database migration required. Windows build not verified. Remaining: persistent connections, LRU/prefetch, USN/resume, extra analysis tools, full diagnostic UI, scroll restoration and other planned UI changes.

### alpha.2.13 revision 2
- Bounded 24-page LRU read cache, keyed by database metadata and query; invalidation before scan/optimize/discover.
- Empty folders and same-size duplicate candidates (not content verified).
- Cancel timed-out queries; reset scan state after response.
- SQL tests: 20 existing + 3 new. Rust/Qt compilation unavailable in this environment.
- Remaining: persistent connections, worker pool, prefetch, independent map worker, scroll restoration, hash verification, exports, USN incremental scan and resume.

### R3
- Export loaded rows to CSV (UTF-8 BOM, quoted fields, formula escaping) or JSON; existing files are not overwritten.
- In-session directory scroll restoration for back/forward and entering directories, bounded to 128 keys; restores page and local offset.
- Modification date now displayed in tree rows.
- Existing SQL regression suite: 23 assertions passed. Rust/Qt compilation unavailable in this environment. Export and scroll UI not runtime tested.
- Remaining: persistent connections, worker pool, prefetch, independent map worker, content hashing, USN and scan resume, full diagnostics.

### R4
Three bounded worker lanes (foreground, map, speculative first child), up to three idle read-only SQLite connections, exclusive mutation gate and connection drain before scan/optimize/discover. Map uses a separate backend and query. Prefetch is best effort and does not recursively prefetch. Queue saturation returns an error. Existing database schema unchanged. Python SQL regression and concurrency model tests passed; Rust/Qt compilation and Windows file locking not tested in this environment. Worker lanes are separate queues, not OS scheduling priorities. External database replacement while GUI runs is unsupported.
