-- Aggregate all files once, then correct for the (usually small) set
-- of duplicate identities. A missing file ID represents an individual file.
-- Do not let the partial file_size_idx turn this sequential pass into
-- millions of random lookups. The temporary table has just one row per root.
CREATE TEMP TABLE si_volume_rollup AS
SELECT volume, count(CASE WHEN kind=0 THEN 1 END) files,
       count(CASE WHEN kind=1 THEN 1 END) dirs,
       sum(CASE WHEN kind=0 THEN bytes ELSE 0 END) bytes,
       sum(CASE WHEN kind=0 THEN coalesce(allocated,0) ELSE 0 END) allocated,
       count(CASE WHEN kind=0 AND allocated IS NULL THEN 1 END) unknown
FROM entries NOT INDEXED GROUP BY volume;
DROP TABLE IF EXISTS volume_stats;
CREATE TABLE volume_stats AS SELECT volume,files,dirs,bytes FROM temp.si_volume_rollup;
CREATE UNIQUE INDEX volume_stats_id ON volume_stats(volume);
DROP TABLE IF EXISTS volume_physical_stats;
CREATE TABLE volume_physical_stats AS
WITH dup AS MATERIALIZED (
  SELECT volume,file_id FROM entries
  WHERE file_id IS NOT NULL AND file_id<>''
  GROUP BY volume,file_id HAVING count(*)>1
), base AS (
  SELECT volume,files n,allocated b,unknown u FROM temp.si_volume_rollup WHERE files>0
), corrections AS (
  SELECT volume,sum(n-1) n_extra,sum(b-coalesce(actual,0)) b_extra,
         sum(u-(actual IS NULL)) u_extra FROM (
    SELECT e.volume,count(*) n,coalesce(sum(e.allocated),0) b,count(*)-count(e.allocated) u,
           CASE WHEN min(e.allocated)=max(e.allocated) AND count(e.allocated)=count(*)
                THEN min(e.allocated) END actual
    FROM dup d CROSS JOIN entries e ON e.volume=d.volume AND e.file_id=d.file_id
    WHERE e.kind=0 GROUP BY d.volume,d.file_id
  ) GROUP BY volume
)
SELECT t.volume,n-coalesce(n_extra,0) identities,
       coalesce(b,0)-coalesce(b_extra,0) allocated_known,u-coalesce(u_extra,0) unknown
FROM base t LEFT JOIN corrections USING(volume);
CREATE UNIQUE INDEX volume_physical_stats_id ON volume_physical_stats(volume);
DROP TABLE temp.si_volume_rollup;
