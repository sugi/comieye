CREATE TABLE roots (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE
);

-- A book opened from the command line has no root and is not listed in the library.
CREATE TABLE books (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    root_id INTEGER REFERENCES roots(id) ON DELETE SET NULL,
    path TEXT NOT NULL UNIQUE,
    -- Folder relative to the root, without a slash at either end. Empty for the root itself.
    folder TEXT NOT NULL DEFAULT '',
    name TEXT NOT NULL,
    -- `name` in a form that sorts in natural order as plain text.
    sort_key TEXT NOT NULL,
    -- The stamp: every derived row below stores the one it was made from, and is ignored when it differs.
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    hash BLOB,
    pages INTEGER NOT NULL DEFAULT 0,
    title TEXT NOT NULL DEFAULT '',
    series TEXT NOT NULL DEFAULT '',
    author TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '',
    -- Normalised path, title, series, author and tags, one per line.
    search_text TEXT NOT NULL DEFAULT '',
    -- 0 = readable, 1 = cannot be read (see `error`), 2 = holds no pages and is not listed
    status INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    -- Books that could not be read are tried again by a newer version of the reading code.
    analyzer INTEGER NOT NULL DEFAULT 0,
    -- Times are in milliseconds since 1970.
    added_at INTEGER NOT NULL,
    missing_since INTEGER,
    last_read_at INTEGER
);
CREATE INDEX books_by_hash ON books(size, hash);
CREATE INDEX books_by_name ON books(sort_key, folder);

CREATE TABLE page_info (
    book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    sizes TEXT NOT NULL
);

CREATE TABLE levels (
    book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    data TEXT NOT NULL
);

CREATE TABLE book_settings (
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (book_id, key)
) WITHOUT ROWID;

CREATE TABLE positions (
    book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    page INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    started_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    active_ms INTEGER NOT NULL DEFAULT 0,
    pages_read INTEGER NOT NULL DEFAULT 0,
    finished INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX sessions_by_book ON sessions(book_id, started_at);
CREATE INDEX sessions_by_time ON sessions(started_at);
