DROP TABLE IF EXISTS volume_stats;
CREATE TABLE volume_stats AS SELECT volume,count(CASE WHEN kind=0 THEN 1 END) files,count(CASE WHEN kind=1 THEN 1 END) dirs,sum(CASE WHEN kind=0 THEN bytes ELSE 0 END) bytes FROM entries GROUP BY volume;
CREATE UNIQUE INDEX volume_stats_id ON volume_stats(volume);
DROP TABLE IF EXISTS name_search;
CREATE VIRTUAL TABLE name_search USING fts5(name,content='entries',content_rowid='id',tokenize='trigram');
INSERT INTO name_search(name_search) VALUES('rebuild');
CREATE INDEX IF NOT EXISTS file_size_idx ON entries(bytes,id) WHERE kind=0;
PRAGMA user_version=2;

DROP TABLE IF EXISTS volume_physical_stats;
CREATE TABLE volume_physical_stats AS SELECT volume,count(*) AS identities,coalesce(sum(allocated),0) AS allocated_known,count(*)-count(allocated) AS unknown FROM (SELECT volume,CASE WHEN file_id IS NULL OR file_id='' THEN 'row:'||id ELSE 'fid:'||file_id END AS identity,CASE WHEN count(allocated)=count(*) AND min(allocated)=max(allocated) THEN max(allocated) ELSE NULL END AS allocated FROM entries WHERE kind=0 GROUP BY volume,identity) GROUP BY volume;
CREATE UNIQUE INDEX volume_physical_stats_id ON volume_physical_stats(volume);
