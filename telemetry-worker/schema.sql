CREATE TABLE IF NOT EXISTS events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  received TEXT NOT NULL,
  sent TEXT NOT NULL,
  event TEXT NOT NULL,
  install TEXT NOT NULL,
  version TEXT NOT NULL,
  os TEXT NOT NULL,
  props TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_received ON events (received);
