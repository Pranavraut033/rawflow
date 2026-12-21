-- SPDX-License-Identifier: GPL-3.0-or-later
-- library.db as written before photo_info existed (S04-A62): sqlite3 .dump of a two-photo library, paths shortened.
PRAGMA foreign_keys=OFF;
BEGIN TRANSACTION;
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
INSERT INTO meta VALUES('schema_version','1');
INSERT INTO meta VALUES('device_id','3aced4564ab6b5ffaa7b3dc5f2e1903e');
CREATE TABLE photos(hash TEXT PRIMARY KEY, size INTEGER NOT NULL, added_at TEXT NOT NULL);
INSERT INTO photos VALUES('4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a',11,'2026-12-21T22:22:42');
INSERT INTO photos VALUES('025395a77cf77848b5a477f1b1ebe957967cb42b1d54e2f0b8520192537b3ca9',11,'2026-12-21T22:22:42');
CREATE TABLE paths(
  path TEXT PRIMARY KEY, hash TEXT NOT NULL REFERENCES photos(hash), present INTEGER NOT NULL DEFAULT 1,
  seen_at TEXT, size INTEGER, mtime_ns INTEGER, folder_id INTEGER REFERENCES folders(id));
INSERT INTO paths VALUES('/photos/a.ARW','4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a',1,'2026-12-21T22:22:42',11,1797891761523302898,1);
INSERT INTO paths VALUES('/photos/b.ARW','025395a77cf77848b5a477f1b1ebe957967cb42b1d54e2f0b8520192537b3ca9',1,'2026-12-21T22:22:42',11,1797891761523491108,1);
CREATE TABLE state(
  hash TEXT PRIMARY KEY REFERENCES photos(hash), doc_json TEXT, cursor INTEGER, next_seq INTEGER NOT NULL DEFAULT 1,
  rating INTEGER NOT NULL DEFAULT 0, flag TEXT NOT NULL DEFAULT '', look_source TEXT NOT NULL DEFAULT 'default', reason TEXT,
  rev_edit INTEGER NOT NULL DEFAULT 0, rev_rating INTEGER NOT NULL DEFAULT 0, rev_flag INTEGER NOT NULL DEFAULT 0,
  dev_edit TEXT NOT NULL DEFAULT '', dev_rating TEXT NOT NULL DEFAULT '', dev_flag TEXT NOT NULL DEFAULT '',
  vv_edit TEXT NOT NULL DEFAULT '{}', vv_rating TEXT NOT NULL DEFAULT '{}', vv_flag TEXT NOT NULL DEFAULT '{}');
INSERT INTO state VALUES('4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a','{"v":2,"preset":"true-natural@1.0.0","ops":[{"basic":{"exposure_ev":0.5}}]}',2,3,4,'','default',NULL,1,1,0,'3aced4564ab6b5ffaa7b3dc5f2e1903e','3aced4564ab6b5ffaa7b3dc5f2e1903e','3aced4564ab6b5ffaa7b3dc5f2e1903e','{"3aced4564ab6b5ffaa7b3dc5f2e1903e":1}','{"3aced4564ab6b5ffaa7b3dc5f2e1903e":1}','{}');
INSERT INTO state VALUES('025395a77cf77848b5a477f1b1ebe957967cb42b1d54e2f0b8520192537b3ca9',NULL,NULL,1,0,'','default',NULL,0,0,0,'3aced4564ab6b5ffaa7b3dc5f2e1903e','3aced4564ab6b5ffaa7b3dc5f2e1903e','3aced4564ab6b5ffaa7b3dc5f2e1903e','{}','{}','{}');
CREATE TABLE history(
  hash TEXT NOT NULL, seq INTEGER NOT NULL, doc_json TEXT NOT NULL, origin TEXT NOT NULL, label TEXT, device TEXT NOT NULL,
  rev INTEGER, doc_hash TEXT, pinned INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, PRIMARY KEY(hash, seq));
INSERT INTO history VALUES('4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a',1,'{"v":2,"preset":"true-natural@1.0.0"}','initial',NULL,'3aced4564ab6b5ffaa7b3dc5f2e1903e',NULL,NULL,0,'2026-12-21T22:22:42');
INSERT INTO history VALUES('4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a',2,'{"v":2,"preset":"true-natural@1.0.0","ops":[{"basic":{"exposure_ev":0.5}}]}','edit',NULL,'3aced4564ab6b5ffaa7b3dc5f2e1903e',NULL,NULL,0,'2026-12-21T22:22:42');
CREATE TABLE exports(
  hash TEXT NOT NULL, path TEXT NOT NULL, edit_hash TEXT, exported_at TEXT NOT NULL,
  format TEXT, width INTEGER, height INTEGER, quality INTEGER, bytes INTEGER, metadata TEXT, enlarge TEXT,
  format_v INTEGER, file_hash TEXT, state TEXT NOT NULL DEFAULT 'done', tmp TEXT, PRIMARY KEY(hash, path));
CREATE TABLE migrations(
  source TEXT NOT NULL, row_id TEXT NOT NULL, hash TEXT, status TEXT NOT NULL, why TEXT, PRIMARY KEY(source, row_id));
CREATE TABLE migration_sources(
  source TEXT PRIMARY KEY, size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL, wal_size INTEGER NOT NULL DEFAULT 0,
  wal_mtime_ns INTEGER NOT NULL DEFAULT 0);
CREATE TABLE folders(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, added_at TEXT NOT NULL);
INSERT INTO folders VALUES(1,'/photos','2026-12-21T22:22:41');
CREATE TABLE pending_files(
  path TEXT PRIMARY KEY, folder_id INTEGER NOT NULL REFERENCES folders(id), size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL,
  kind TEXT NOT NULL, fail_count INTEGER NOT NULL DEFAULT 0, found_at TEXT NOT NULL);
CREATE TABLE pairs(
  jpeg_path TEXT PRIMARY KEY, raw_path TEXT NOT NULL, folder_id INTEGER NOT NULL REFERENCES folders(id));
CREATE TABLE photo_meta(
  hash TEXT PRIMARY KEY REFERENCES photos(hash), kind TEXT NOT NULL, captured_at TEXT, width INTEGER NOT NULL DEFAULT 0,
  height INTEGER NOT NULL DEFAULT 0, orientation INTEGER NOT NULL DEFAULT 1, camera TEXT, lens TEXT, iso INTEGER,
  shutter_s REAL, aperture REAL, focal_mm REAL);
INSERT INTO photo_meta VALUES('4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a','raw',NULL,0,0,1,NULL,NULL,NULL,NULL,NULL,NULL);
INSERT INTO photo_meta VALUES('025395a77cf77848b5a477f1b1ebe957967cb42b1d54e2f0b8520192537b3ca9','raw',NULL,0,0,1,NULL,NULL,NULL,NULL,NULL,NULL);
CREATE TABLE photo_checks(hash TEXT PRIMARY KEY, v INTEGER NOT NULL, suggestion TEXT NOT NULL, measured_at TEXT NOT NULL);
CREATE TABLE preset_revs(
  id TEXT PRIMARY KEY, rev INTEGER NOT NULL DEFAULT 0, device TEXT NOT NULL DEFAULT '', vv TEXT NOT NULL DEFAULT '{}');
CREATE TABLE tombstones(
  kind TEXT NOT NULL, key TEXT NOT NULL, deleted INTEGER NOT NULL, rev INTEGER NOT NULL, device TEXT NOT NULL,
  device_name TEXT NOT NULL, PRIMARY KEY(kind, key));
CREATE TABLE ui_settings(
  id INTEGER PRIMARY KEY CHECK (id = 1), value TEXT NOT NULL, rev INTEGER NOT NULL DEFAULT 0,
  device TEXT NOT NULL DEFAULT '', vv TEXT NOT NULL DEFAULT '{}');
INSERT INTO ui_settings VALUES(1,'{"author_name":"Me","export_settings":{"enlarge":"None","format":"jpeg","jobs":4,"metadata":"all","name":"{name}","quality":90,"resize":"Original","scope":"pending"},"favourite_presets":[],"hidden_presets":[],"learning_mode":true,"panel_layout":{"hidden":[],"pinned":[],"promoted":[],"reset_gen":0},"paste_groups":["preset","light","wb","colour","detail","effects"],"show_paired_jpegs":false,"theme":"system"}',0,'','{}');
CREATE TABLE local_settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE INDEX paths_hash ON paths(hash);
CREATE UNIQUE INDEX history_loser ON history(hash, rev, device, doc_hash) WHERE doc_hash IS NOT NULL;
COMMIT;
