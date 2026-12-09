use rusqlite::{params, Connection, OptionalExtension};
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("cosmic-clipboard")
}

pub const MAX_ENTRIES: i64 = 500;

// 收藏条目与文件条目不参与任何自动或手动清理。
const UNPROTECTED: &str = "favorite = 0 AND id NOT IN
    (SELECT entry_id FROM contents WHERE mime IN ('text/uri-list', 'x-special/gnome-copied-files'))";

pub struct EntryMeta {
    pub id: i64,
    pub preview: String,
    pub favorite: bool,
    pub has_text: bool,
    pub has_image: bool,
    pub files: Vec<String>,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open_default() -> Result<Self, String> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Self::open(&dir.join("history.db"))
    }

    pub fn open(path: &PathBuf) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.busy_timeout(std::time::Duration::from_millis(3000))
            .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS entries (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 creation INTEGER NOT NULL,
                 favorite INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS idx_entries_creation ON entries(creation DESC);
             CREATE TABLE IF NOT EXISTS contents (
                 entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
                 mime TEXT NOT NULL,
                 content BLOB NOT NULL,
                 PRIMARY KEY (entry_id, mime)
             );",
        )
        .map_err(|e| e.to_string())?;
        let has_favorite: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('entries') WHERE name = 'favorite'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if !has_favorite {
            conn.execute_batch(
                "ALTER TABLE entries ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;",
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(Self { conn })
    }

    fn rank(mime: &str) -> u8 {
        match mime {
            "text/uri-list" => 0,
            "text/plain" => 1,
            "image/png" => 2,
            "image/jpeg" => 3,
            "image/gif" => 4,
            "image/webp" => 5,
            "image/bmp" => 6,
            m if m.starts_with("image/") => 7,
            "text/html" => 8,
            _ => 9,
        }
    }

    fn pick<'a>(contents: &'a [(String, Vec<u8>)]) -> Option<&'a (String, Vec<u8>)> {
        contents.iter().min_by_key(|(mime, _)| Self::rank(mime))
    }

    fn newest_content(&self, mime: &str) -> Option<Vec<u8>> {
        self.conn
            .query_row(
                "SELECT c.content FROM contents c
                 WHERE c.mime = ?1
                 ORDER BY c.entry_id DESC LIMIT 1",
                params![mime],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn insert_entry(&mut self, contents: Vec<(String, Vec<u8>)>) -> bool {
        let Some((mime, bytes)) = Self::pick(&contents) else {
            return false;
        };
        if let Some(newest) = self.newest_content(mime) {
            if &newest == bytes {
                return false;
            }
        }
        let Ok(tx) = self.conn.transaction() else {
            return false;
        };
        let now = now_ms();
        let ok = tx
            .execute("INSERT INTO entries (creation) VALUES (?1)", params![now])
            .map(|_| tx.last_insert_rowid())
            .and_then(|id| {
                for (mime, content) in &contents {
                    tx.execute(
                        "INSERT OR REPLACE INTO contents (entry_id, mime, content) VALUES (?1, ?2, ?3)",
                        params![id, mime, content],
                    )?;
                }
                Ok(id)
            });
        if ok.is_err() {
            return false;
        }
        tx.commit().is_ok()
    }

    pub fn list_recent(&self, limit: u32) -> Vec<EntryMeta> {
        let mut stmt = match self.conn.prepare(
            "SELECT e.id, e.favorite,
                    EXISTS(SELECT 1 FROM contents c WHERE c.entry_id = e.id AND c.mime IN ('text/plain', 'text/html')),
                    EXISTS(SELECT 1 FROM contents c WHERE c.entry_id = e.id AND c.mime LIKE 'image/%'),
                    EXISTS(SELECT 1 FROM contents c WHERE c.entry_id = e.id AND c.mime IN ('text/uri-list', 'x-special/gnome-copied-files'))
             FROM entries e ORDER BY e.id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows: Vec<(i64, bool, bool, bool, bool)> = stmt
            .query_map(params![limit], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .ok()
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        rows.into_iter()
            .map(|(id, favorite, has_text, has_image, has_uri)| {
                let files = if has_uri { self.file_paths(id) } else { Vec::new() };
                let is_file = !files.is_empty();
                EntryMeta {
                    id,
                    preview: if is_file {
                        file_preview(&files)
                    } else {
                        self.preview(id)
                    },
                    favorite,
                    has_text: has_text && !is_file,
                    has_image,
                    files,
                }
            })
            .collect()
    }

    fn file_paths(&self, id: i64) -> Vec<String> {
        let mut stmt = match self.conn.prepare(
            "SELECT mime, content FROM contents
             WHERE entry_id = ?1 AND mime IN ('text/uri-list', 'x-special/gnome-copied-files')
             ORDER BY CASE mime WHEN 'text/uri-list' THEN 0 ELSE 1 END",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows: Vec<(String, Vec<u8>)> = stmt
            .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok()
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        for (mime, bytes) in rows {
            let text = String::from_utf8_lossy(&bytes);
            let body = if mime == "x-special/gnome-copied-files" {
                text.split_once('\n').map(|(_, rest)| rest).unwrap_or("")
            } else {
                &text
            };
            let paths = parse_file_uris(body);
            if !paths.is_empty() {
                return paths;
            }
        }
        Vec::new()
    }

    pub fn toggle_favorite(&self, id: i64) -> bool {
        if self
            .conn
            .execute(
                "UPDATE entries SET favorite = 1 - favorite WHERE id = ?1",
                params![id],
            )
            .is_err()
        {
            return false;
        }
        self.conn
            .query_row(
                "SELECT favorite FROM entries WHERE id = ?1",
                params![id],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false)
    }

    fn preview(&self, id: i64) -> String {
        let text: Option<(String, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT mime, content FROM contents
                 WHERE entry_id = ?1 AND mime IN ('text/plain', 'text/html')
                 ORDER BY CASE mime WHEN 'text/plain' THEN 0 ELSE 1 END LIMIT 1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        if let Some((mime, bytes)) = text {
            let s = String::from_utf8_lossy(&bytes);
            let line: String = s
                .replace(['\r', '\n', '\t'], " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let line = if mime == "text/html" {
                let stripped: String = line
                    .split('<')
                    .next()
                    .map(str::to_string)
                    .unwrap_or_default();
                if stripped.is_empty() { line } else { stripped }
            } else {
                line
            };
            let truncated: String = line.chars().take(140).collect();
            if !truncated.is_empty() {
                return truncated;
            }
        }
        let image: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT mime, length(content) FROM contents
                 WHERE entry_id = ?1 AND mime LIKE 'image/%' LIMIT 1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        if let Some((mime, len)) = image {
            let kind = mime.trim_start_matches("image/").to_uppercase();
            return format!("[图片 {kind} {} KiB]", len / 1024);
        }
        "[二进制数据]".to_string()
    }

    pub fn content(&self, id: i64) -> Option<(String, Vec<u8>)> {
        let mut stmt = self
            .conn
            .prepare("SELECT mime, content FROM contents WHERE entry_id = ?1")
            .ok()?;
        let rows: Vec<(String, Vec<u8>)> = stmt
            .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok()?
            .filter_map(|r| r.ok())
            .collect();
        Self::pick(&rows).cloned()
    }

    pub fn count(&self) -> i64 {
        self.conn
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))
            .unwrap_or(0)
    }

    pub fn wipe(&mut self) -> bool {
        self.conn
            .execute(&format!("DELETE FROM entries WHERE {UNPROTECTED}"), [])
            .map(|_| true)
            .unwrap_or(false)
    }

    pub fn retain(&mut self, days: u32) -> bool {
        let cutoff = now_ms() - days as i64 * 86400_000;
        self.conn
            .execute(
                &format!("DELETE FROM entries WHERE {UNPROTECTED} AND creation < ?1"),
                params![cutoff],
            )
            .map(|_| true)
            .unwrap_or(false)
    }

    pub fn prune(&mut self, max: i64) -> bool {
        self.conn
            .execute(
                &format!(
                    "DELETE FROM entries WHERE {UNPROTECTED} AND id NOT IN
                     (SELECT id FROM entries ORDER BY id DESC LIMIT ?1)"
                ),
                params![max],
            )
            .map(|_| true)
            .unwrap_or(false)
    }

    pub fn contents_all(&self, id: i64) -> Vec<(String, Vec<u8>)> {
        let mut stmt = match self
            .conn
            .prepare("SELECT mime, content FROM contents WHERE entry_id = ?1")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok()
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    pub fn import_cliphist(&mut self, skip_ids: &[String]) -> Result<(usize, usize), String> {
        let out = Command::new("cliphist")
            .arg("list")
            .output()
            .map_err(|e| format!("无法运行 cliphist: {e}"))?;
        let list = String::from_utf8_lossy(&out.stdout);
        let mut items: Vec<u64> = list
            .lines()
            .filter_map(|l| l.split_once('\t').and_then(|(id, _)| id.trim().parse().ok()))
            .filter(|id: &u64| !skip_ids.contains(&id.to_string()))
            .collect();
        items.sort_unstable();
        let total = items.len();
        let idtimes = parse_idtimes();
        let now = now_ms();
        let mut imported = 0usize;
        for (i, id) in items.iter().enumerate() {
            let out = match Command::new("cliphist")
                .arg("decode")
                .arg(id.to_string())
                .output()
            {
                Ok(o) if o.status.success() && !o.stdout.is_empty() => o,
                _ => continue,
            };
            let mime = sniff_mime(&out.stdout);
            let creation = idtimes
                .get(id)
                .copied()
                .unwrap_or_else(|| now - (total - i) as i64 * 1000);
            if self.insert_with_creation(vec![(mime.to_string(), out.stdout)], creation) {
                imported += 1;
            }
        }
        Ok((imported, total))
    }

    fn insert_with_creation(&mut self, contents: Vec<(String, Vec<u8>)>, creation: i64) -> bool {
        let Ok(tx) = self.conn.transaction() else {
            return false;
        };
        let ok = tx
            .execute(
                "INSERT INTO entries (creation) VALUES (?1)",
                params![creation],
            )
            .and_then(|_| {
                let id = tx.last_insert_rowid();
                for (mime, content) in &contents {
                    tx.execute(
                        "INSERT OR REPLACE INTO contents (entry_id, mime, content) VALUES (?1, ?2, ?3)",
                        params![id, mime, content],
                    )?;
                }
                Ok(())
            });
        if ok.is_err() {
            return false;
        }
        tx.commit().is_ok()
    }
}

fn parse_file_uris(body: &str) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.strip_prefix("file://"))
        .map(|rest| rest.strip_prefix("localhost").unwrap_or(rest))
        .map(percent_decode)
        .filter(|path| !path.is_empty())
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn file_preview(paths: &[String]) -> String {
    let first = std::path::Path::new(&paths[0])
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| paths[0].clone());
    if paths.len() == 1 {
        first
    } else {
        format!("{first} 等 {} 个文件", paths.len())
    }
}

fn sniff_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        return "image/png";
    }
    if bytes.starts_with(b"\xFF\xD8\xFF") {
        return "image/jpeg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if std::str::from_utf8(bytes).is_ok() && !bytes.contains(&0) {
        return "text/plain";
    }
    "application/octet-stream"
}

fn parse_idtimes() -> std::collections::HashMap<u64, i64> {
    let mut map = std::collections::HashMap::new();
    let Some(home) = std::env::var_os("HOME") else {
        return map;
    };
    let path = PathBuf::from(home).join(".cache/cliphist-idtimes");
    let Ok(text) = std::fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(ts), Some(id)) = (it.next(), it.next()) else {
            continue;
        };
        let (Ok(ts), Ok(id)) = (ts.parse::<i64>(), id.parse::<u64>()) else {
            continue;
        };
        map.entry(id).or_insert(ts * 1000);
    }
    map
}
