DROP TABLE IF EXISTS name_search;
CREATE VIRTUAL TABLE name_search USING fts5(name,content='entries',content_rowid='id',tokenize='trigram');
INSERT INTO name_search(name_search) VALUES('rebuild');
CREATE INDEX IF NOT EXISTS file_size_idx ON entries(bytes,id) WHERE kind=0;
