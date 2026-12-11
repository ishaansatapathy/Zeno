-- Catalogue search tolerates typos by also matching titles that are close to the query (pg_trgm word similarity).
-- That branch was written as `word_similarity(...) >= 0.4`, which no index can serve, and joined to the full-text
-- match with OR, so every search read every published course (128 ms on 20 000 courses, 4 of 5 searches' worth of the
-- database time under load). The operator form `<%` can use a trigram index, and the planner then ORs the two indexes.
-- The query sets the threshold for its own transaction (`pg_trgm.word_similarity_threshold`), so nothing depends on a
-- setting of the database, which a dump and restore would not carry over.
create index courses_title_trgm_idx on courses using gin (lower(title) gin_trgm_ops)
    where status = 'published' and deleted_at is null;
