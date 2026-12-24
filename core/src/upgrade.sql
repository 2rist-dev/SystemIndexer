DROP TABLE IF EXISTS volume_stats;
CREATE TABLE volume_stats AS SELECT volume,count(CASE WHEN kind=0 THEN 1 END) files,count(CASE WHEN kind=1 THEN 1 END) dirs,sum(CASE WHEN kind=0 THEN bytes ELSE 0 END) bytes FROM entries GROUP BY volume;
CREATE UNIQUE INDEX volume_stats_id ON volume_stats(volume);
DROP TABLE IF EXISTS name_search;
CREATE VIRTUAL TABLE name_search USING fts5(name,content='entries',content_rowid='id',tokenize='trigram');
INSERT INTO name_search(name_search) VALUES('rebuild');
CREATE INDEX IF NOT EXISTS file_size_idx ON entries(bytes,id) WHERE kind=0;
PRAGMA user_version=2;
