CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE free_space_samples (id INTEGER PRIMARY KEY, volume TEXT NOT NULL, at INTEGER NOT NULL, free_bytes INTEGER NOT NULL, total_bytes INTEGER NOT NULL);
CREATE TABLE cleanup_runs (id TEXT PRIMARY KEY, plan_id TEXT NOT NULL, plan_json TEXT NOT NULL, started_at INTEGER NOT NULL, finished_at INTEGER, state TEXT NOT NULL, volume TEXT NOT NULL, free_before INTEGER NOT NULL, free_after INTEGER, expected_bytes INTEGER NOT NULL, trash_bytes INTEGER NOT NULL DEFAULT 0, involves_docker INTEGER NOT NULL DEFAULT 0);
INSERT INTO free_space_samples(volume, at, free_bytes, total_bytes) VALUES ('home', 100, 40, 500), ('/Volumes/x', 100, 1, 2);
INSERT INTO cleanup_runs(id, plan_id, plan_json, started_at, state, volume, free_before, free_after, expected_bytes) VALUES ('a', 'p', '{}', 200, 'finished', 'home', 5, 9, 4), ('b', 'p', '{}', 300, 'running', 'home', 5, NULL, 4);
PRAGMA user_version = 4;
