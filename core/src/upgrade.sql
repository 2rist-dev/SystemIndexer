DROP TABLE IF EXISTS name_search;
CREATE VIRTUAL TABLE name_search USING fts5(name,content='entries',content_rowid='id',tokenize='trigram',columnsize=0);
-- Delay small merges during bulk ingestion. Restore the normal merge policy
-- for live updates as part of the same transaction.
INSERT INTO name_search(name_search,rank) VALUES('automerge',0),('crisismerge',32),('hashsize',8388608),('pgsz',8192);
