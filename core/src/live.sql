
-- Schema after the initial scan. Search stays consistent even for SQL clients.
CREATE TRIGGER IF NOT EXISTS si_name_ai AFTER INSERT ON entries BEGIN
    INSERT INTO name_search(rowid,name) VALUES(new.id,new.name);
END;
CREATE TRIGGER IF NOT EXISTS si_name_ad AFTER DELETE ON entries BEGIN
    INSERT INTO name_search(name_search,rowid,name) VALUES('delete',old.id,old.name);
END;
CREATE TRIGGER IF NOT EXISTS si_name_au AFTER UPDATE OF name,id ON entries
WHEN old.name IS NOT new.name OR old.id IS NOT new.id BEGIN
    INSERT INTO name_search(name_search,rowid,name) VALUES('delete',old.id,old.name);
    INSERT INTO name_search(rowid,name) VALUES(new.id,new.name);
END;
CREATE TABLE IF NOT EXISTS journal_checkpoint(
    volume INTEGER PRIMARY KEY,journal_id TEXT NOT NULL,start_usn INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS scan_config(rules TEXT);
INSERT INTO scan_config SELECT '' WHERE NOT EXISTS(SELECT 1 FROM scan_config);
CREATE TABLE IF NOT EXISTS index_meta(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    revision INTEGER NOT NULL, prepared_at INTEGER NOT NULL,
    checked_at INTEGER, changed_at INTEGER);
INSERT OR IGNORE INTO index_meta VALUES(1,1,unixepoch(),NULL,NULL);
CREATE TABLE IF NOT EXISTS change_log(
    seq INTEGER PRIMARY KEY AUTOINCREMENT,at INTEGER NOT NULL,action TEXT NOT NULL,
    path TEXT NOT NULL,previous_path TEXT,kind INTEGER NOT NULL,bytes INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS errors_path ON errors(volume,path);
CREATE INDEX IF NOT EXISTS si_dir_identity ON entries(volume, file_id) WHERE kind=1 AND file_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS si_index_generation(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS si_root_checks(volume INTEGER PRIMARY KEY,checked_at INTEGER,updated_at INTEGER,method TEXT);
INSERT INTO si_index_generation SELECT lower(hex(randomblob(16))) WHERE NOT EXISTS(SELECT 1 FROM si_index_generation);
PRAGMA user_version=3;
