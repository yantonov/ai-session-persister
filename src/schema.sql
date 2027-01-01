PRAGMA application_id = 0x41495350;
PRAGMA user_version = 1;

CREATE TABLE sessions (
    id                 INTEGER PRIMARY KEY,
    provider           TEXT NOT NULL CHECK (provider IN ('claude', 'codex', 'pi')),
    external_id        TEXT NOT NULL,
    cwd                TEXT,
    parent_external_id TEXT,
    title              TEXT,
    model              TEXT,
    started_at         TEXT,
    updated_at         TEXT,
    source_path        TEXT NOT NULL,
    UNIQUE (provider, external_id)
);

CREATE TABLE records (
    session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    line_no    INTEGER NOT NULL,
    raw        TEXT NOT NULL,
    PRIMARY KEY (session_id, line_no)
);

CREATE TABLE events (
    session_id       INTEGER NOT NULL,
    line_no          INTEGER NOT NULL,
    block_no         INTEGER NOT NULL,
    kind             TEXT NOT NULL
                     CHECK (kind IN ('message', 'tool_call', 'tool_result', 'checkpoint')),
    timestamp        TEXT,
    role             TEXT,
    text             TEXT,
    model            TEXT,
    usage_json       TEXT,
    native_id        TEXT,
    native_parent_id TEXT,
    tool_call_id     TEXT,
    tool_name        TEXT,
    is_error         INTEGER,
    PRIMARY KEY (session_id, line_no, block_no),
    FOREIGN KEY (session_id, line_no)
        REFERENCES records(session_id, line_no) ON DELETE CASCADE
);

CREATE INDEX events_tool_call ON events (session_id, tool_call_id);

CREATE VIEW tool_calls AS
SELECT c.session_id, c.tool_call_id, c.tool_name,
       c.text AS arguments, r.text AS result, r.is_error,
       c.timestamp AS started_at, r.timestamp AS completed_at
FROM events c
LEFT JOIN events r
       ON r.session_id = c.session_id
      AND r.tool_call_id = c.tool_call_id
      AND r.kind = 'tool_result'
WHERE c.kind = 'tool_call';
