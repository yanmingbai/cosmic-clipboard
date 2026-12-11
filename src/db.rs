use rusqlite::{Connection, OptionalExtension, params};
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

// 收藏条目与文件条目不参与任何自动或手动清理；置顶条目不在此列，仍会被清理。
// 回收站里的条目只按回收站自己的保留期清理，清理历史不动它们。
const UNPROTECTED: &str = "deleted_at IS NULL AND favorite = 0 AND id NOT IN
    (SELECT entry_id FROM contents WHERE mime IN ('text/uri-list', 'x-special/gnome-copied-files'))";

pub struct EntryMeta {
    pub id: i64,
    pub preview: String,
    pub favorite: bool,
    pub pinned: bool,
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
                 favorite INTEGER NOT NULL DEFAULT 0,
                 pinned INTEGER NOT NULL DEFAULT 0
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
        for column in ["favorite", "pinned"] {
            let exists: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('entries') WHERE name = ?1",
                    params![column],
                    |r| r.get::<_, i64>(0),
                )
                .map(|n| n > 0)
                .unwrap_or(false);
            if !exists {
                conn.execute_batch(&format!(
                    "ALTER TABLE entries ADD COLUMN {column} INTEGER NOT NULL DEFAULT 0;"
                ))
                .map_err(|e| e.to_string())?;
            }
        }
        // 回收站：NULL 表示正常条目，非 NULL 是被删进回收站的时间戳。
        let has_deleted_at: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('entries') WHERE name = 'deleted_at'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if !has_deleted_at {
            conn.execute_batch("ALTER TABLE entries ADD COLUMN deleted_at INTEGER;")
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

    fn pick(contents: &[(String, Vec<u8>)]) -> Option<&(String, Vec<u8>)> {
        contents.iter().min_by_key(|(mime, _)| Self::rank(mime))
    }

    fn newest_content(&self, mime: &str) -> Option<Vec<u8>> {
        self.conn
            .query_row(
                "SELECT c.content FROM contents c JOIN entries e ON e.id = c.entry_id
                 WHERE c.mime = ?1 AND e.deleted_at IS NULL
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
        if let Some(newest) = self.newest_content(mime)
            && &newest == bytes
        {
            return false;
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
        self.list_entries("e.deleted_at IS NULL", "e.pinned DESC, e.id DESC", limit)
    }

    // 回收站里的条目，最近删的排在前面。
    pub fn list_trash(&self, limit: u32) -> Vec<EntryMeta> {
        self.list_entries("e.deleted_at IS NOT NULL", "e.deleted_at DESC", limit)
    }

    fn list_entries(&self, filter: &str, order: &str, limit: u32) -> Vec<EntryMeta> {
        let mut stmt = match self.conn.prepare(&format!(
            "SELECT e.id, e.favorite, e.pinned,
                    EXISTS(SELECT 1 FROM contents c WHERE c.entry_id = e.id AND c.mime IN ('text/plain', 'text/html')),
                    EXISTS(SELECT 1 FROM contents c WHERE c.entry_id = e.id AND c.mime LIKE 'image/%'),
                    EXISTS(SELECT 1 FROM contents c WHERE c.entry_id = e.id AND c.mime IN ('text/uri-list', 'x-special/gnome-copied-files'))
             FROM entries e WHERE {filter} ORDER BY {order} LIMIT ?1"
        )) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows: Vec<(i64, bool, bool, bool, bool, bool)> = stmt
            .query_map(params![limit], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .ok()
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        rows.into_iter()
            .map(|(id, favorite, pinned, has_text, has_image, has_uri)| {
                let files = if has_uri {
                    self.file_paths(id)
                } else {
                    Vec::new()
                };
                let is_file = !files.is_empty();
                EntryMeta {
                    id,
                    // 文件条目的预览由界面按当前语言生成，这里留空。
                    preview: if is_file {
                        String::new()
                    } else {
                        self.preview(id)
                    },
                    favorite,
                    pinned,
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
        self.toggle_flag("favorite", id)
    }

    pub fn toggle_pinned(&self, id: i64) -> bool {
        self.toggle_flag("pinned", id)
    }

    fn toggle_flag(&self, column: &str, id: i64) -> bool {
        if self
            .conn
            .execute(
                &format!("UPDATE entries SET {column} = 1 - {column} WHERE id = ?1"),
                params![id],
            )
            .is_err()
        {
            return false;
        }
        self.conn
            .query_row(
                &format!("SELECT {column} FROM entries WHERE id = ?1"),
                params![id],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false)
    }

    pub fn delete_entry(&self, id: i64) -> bool {
        self.conn
            .execute("DELETE FROM entries WHERE id = ?1", params![id])
            .map(|changed| changed > 0)
            .unwrap_or(false)
    }

    // 软删除：条目进回收站，收藏、置顶等状态原样保留。
    pub fn trash_entry(&self, id: i64) -> bool {
        self.conn
            .execute(
                "UPDATE entries SET deleted_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
                params![id, now_ms()],
            )
            .map(|changed| changed > 0)
            .unwrap_or(false)
    }

    pub fn restore_entry(&self, id: i64) -> bool {
        self.conn
            .execute(
                "UPDATE entries SET deleted_at = NULL WHERE id = ?1 AND deleted_at IS NOT NULL",
                params![id],
            )
            .map(|changed| changed > 0)
            .unwrap_or(false)
    }

    // 彻底删除回收站里的一条。
    pub fn purge_entry(&self, id: i64) -> bool {
        self.conn
            .execute(
                "DELETE FROM entries WHERE id = ?1 AND deleted_at IS NOT NULL",
                params![id],
            )
            .map(|changed| changed > 0)
            .unwrap_or(false)
    }

    // 清掉回收站里超过保留天数的条目。
    pub fn purge_trash(&self, days: u32) -> bool {
        let cutoff = now_ms() - days as i64 * 86_400_000;
        self.conn
            .execute(
                "DELETE FROM entries WHERE deleted_at IS NOT NULL AND deleted_at < ?1",
                params![cutoff],
            )
            .map(|_| true)
            .unwrap_or(false)
    }

    pub fn empty_trash(&self) -> bool {
        self.conn
            .execute("DELETE FROM entries WHERE deleted_at IS NOT NULL", [])
            .map(|_| true)
            .unwrap_or(false)
    }

    // 改写条目的文本内容；旧文本连同 text/html 一起删掉，避免留下过期副本。
    pub fn update_text(&mut self, id: i64, text: &str) -> bool {
        let Ok(tx) = self.conn.transaction() else {
            return false;
        };
        let ok = tx
            .execute(
                "DELETE FROM contents
                 WHERE entry_id = ?1 AND mime IN ('text/plain', 'text/html')",
                params![id],
            )
            .and_then(|_| {
                tx.execute(
                    "INSERT INTO contents (entry_id, mime, content)
                     VALUES (?1, 'text/plain', ?2)",
                    params![id, text.as_bytes()],
                )
            });
        if ok.is_err() {
            return false;
        }
        tx.commit().is_ok()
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
            return format!("[{kind} {} KiB]", len / 1024);
        }
        "[BIN]".to_string()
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
            .query_row(
                "SELECT COUNT(*) FROM entries WHERE deleted_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    pub fn wipe(&mut self) -> bool {
        self.conn
            .execute(&format!("DELETE FROM entries WHERE {UNPROTECTED}"), [])
            .map(|_| true)
            .unwrap_or(false)
    }

    pub fn retain(&mut self, days: u32) -> bool {
        let cutoff = now_ms() - days as i64 * 86_400_000;
        self.conn
            .execute(
                &format!("DELETE FROM entries WHERE {UNPROTECTED} AND creation < ?1"),
                params![cutoff],
            )
            .map(|_| true)
            .unwrap_or(false)
    }

    pub fn prune(&mut self, max: i64) -> bool {
        // 0 是「永久」：LIMIT 0 会把未受保护的条目全删掉，所以直接跳过。
        if max <= 0 {
            return true;
        }
        self.conn
            .execute(
                &format!(
                    "DELETE FROM entries WHERE {UNPROTECTED} AND id NOT IN
                     (SELECT id FROM entries WHERE deleted_at IS NULL ORDER BY id DESC LIMIT ?1)"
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
            .filter_map(|l| {
                l.split_once('\t')
                    .and_then(|(id, _)| id.trim().parse().ok())
            })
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

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDb {
        db: Db,
        dir: PathBuf,
    }

    impl TempDb {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "cosmic-clipboard-test-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let db = Db::open(&dir.join("history.db")).unwrap();
            Self { db, dir }
        }

        fn text(&mut self, body: &str) -> bool {
            self.db
                .insert_entry(vec![("text/plain".to_string(), body.as_bytes().to_vec())])
        }

        fn files(&mut self, paths: &[&str]) -> bool {
            let uri: String = paths.iter().map(|p| format!("file://{p}\n")).collect();
            self.db.insert_entry(vec![
                ("text/uri-list".to_string(), uri.clone().into_bytes()),
                (
                    "x-special/gnome-copied-files".to_string(),
                    format!("copy\n{uri}").into_bytes(),
                ),
            ])
        }

        fn ids(&self) -> Vec<i64> {
            let mut stmt = self
                .db
                .conn
                .prepare("SELECT id FROM entries ORDER BY id")
                .unwrap();
            stmt.query_map([], |r| r.get::<_, i64>(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        }

        fn set_creation(&self, id: i64, days_ago: i64) {
            self.db
                .conn
                .execute(
                    "UPDATE entries SET creation = ?1 WHERE id = ?2",
                    params![now_ms() - days_ago * 86_400_000, id],
                )
                .unwrap();
        }

        fn set_deleted_at(&self, id: i64, days_ago: i64) {
            self.db
                .conn
                .execute(
                    "UPDATE entries SET deleted_at = ?1 WHERE id = ?2",
                    params![now_ms() - days_ago * 86_400_000, id],
                )
                .unwrap();
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn insert_skips_consecutive_duplicates() {
        let mut t = TempDb::new("dedup");
        assert!(t.text("hello"));
        assert!(!t.text("hello"));
        assert_eq!(t.db.count(), 1);
        assert!(t.text("world"));
        // 只和最新一条比较，所以隔一条再复制相同内容仍会新建条目。
        assert!(t.text("hello"));
        assert_eq!(t.db.count(), 3);
    }

    #[test]
    fn insert_ignores_empty_content() {
        let mut t = TempDb::new("empty");
        assert!(!t.db.insert_entry(Vec::new()));
        assert_eq!(t.db.count(), 0);
    }

    #[test]
    fn wipe_keeps_favorites_and_files() {
        let mut t = TempDb::new("wipe");
        t.text("a");
        t.text("b");
        t.files(&["/tmp/one.txt"]);
        t.db.toggle_favorite(2);
        assert!(t.db.wipe());
        assert_eq!(t.ids(), vec![2, 3]);
    }

    #[test]
    fn retain_drops_old_unprotected_entries() {
        let mut t = TempDb::new("retain");
        t.text("old favorite");
        t.text("old plain");
        t.files(&["/tmp/keep.txt"]);
        t.db.toggle_favorite(1);
        t.set_creation(1, 30);
        t.set_creation(2, 30);
        assert!(t.db.retain(7));
        assert_eq!(t.ids(), vec![1, 3]);
    }

    #[test]
    fn retain_keeps_recent_entries() {
        let mut t = TempDb::new("retain-recent");
        t.text("recent");
        t.set_creation(1, 3);
        assert!(t.db.retain(7));
        assert_eq!(t.ids(), vec![1]);
    }

    #[test]
    fn prune_keeps_newest_and_protected_entries() {
        let mut t = TempDb::new("prune");
        for i in 0..6 {
            t.text(&format!("item {i}"));
        }
        t.files(&["/tmp/keep.txt"]);
        t.db.toggle_favorite(1);
        assert!(t.db.prune(3));
        assert_eq!(t.ids(), vec![1, 5, 6, 7]);
    }

    #[test]
    fn prune_zero_means_no_limit() {
        let mut t = TempDb::new("prune-forever");
        for i in 0..4 {
            t.text(&format!("item {i}"));
        }
        assert!(t.db.prune(0));
        assert_eq!(t.ids(), vec![1, 2, 3, 4]);
    }

    #[test]
    fn list_recent_classifies_entries() {
        let mut t = TempDb::new("list");
        t.text("plain text");
        t.db.insert_entry(vec![(
            "image/png".to_string(),
            b"\x89PNG\r\n\x1a\n".to_vec(),
        )]);
        t.files(&["/tmp/a.txt", "/tmp/b.txt"]);
        let entries = t.db.list_recent(10);
        assert_eq!(entries.len(), 3);

        let file = &entries[0];
        assert_eq!(
            file.files,
            vec!["/tmp/a.txt".to_string(), "/tmp/b.txt".to_string()]
        );
        assert!(!file.has_text);
        assert!(file.preview.is_empty());

        let image = &entries[1];
        assert!(image.has_image);
        assert!(!image.has_text);
        assert!(image.preview.starts_with("[PNG"));

        let text = &entries[2];
        assert!(text.has_text);
        assert!(text.files.is_empty());
        assert_eq!(text.preview, "plain text");
    }

    #[test]
    fn content_prefers_uri_list_and_contents_all_returns_every_mime() {
        let mut t = TempDb::new("content");
        t.files(&["/tmp/a.txt"]);
        let id = t.ids()[0];
        let (mime, bytes) = t.db.content(id).unwrap();
        assert_eq!(mime, "text/uri-list");
        assert_eq!(String::from_utf8(bytes).unwrap(), "file:///tmp/a.txt\n");
        assert_eq!(t.db.contents_all(id).len(), 2);
    }

    #[test]
    fn toggle_favorite_flips_state() {
        let mut t = TempDb::new("favorite");
        t.text("x");
        let id = t.ids()[0];
        assert!(t.db.toggle_favorite(id));
        assert!(!t.db.toggle_favorite(id));
    }

    #[test]
    fn pinned_entries_sort_first() {
        let mut t = TempDb::new("pin");
        t.text("a");
        t.text("b");
        t.text("c");
        assert!(t.db.toggle_pinned(1));
        let entries = t.db.list_recent(10);
        let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![1, 3, 2]);
        assert!(entries[0].pinned);
        assert!(!entries[1].pinned);
    }

    #[test]
    fn toggle_pinned_flips_state() {
        let mut t = TempDb::new("pin-toggle");
        t.text("x");
        let id = t.ids()[0];
        assert!(t.db.toggle_pinned(id));
        assert!(!t.db.toggle_pinned(id));
    }

    #[test]
    fn pinned_entries_are_still_cleaned_up() {
        let mut t = TempDb::new("pin-clean");
        t.text("pinned");
        t.db.toggle_pinned(1);
        assert!(t.db.wipe());
        assert!(t.ids().is_empty());
    }

    #[test]
    fn delete_entry_removes_entry_and_contents() {
        let mut t = TempDb::new("delete");
        t.text("x");
        let id = t.ids()[0];
        assert!(t.db.delete_entry(id));
        assert_eq!(t.db.count(), 0);
        assert!(t.db.contents_all(id).is_empty());
        assert!(!t.db.delete_entry(id));
    }

    #[test]
    fn preview_collapses_whitespace_and_truncates() {
        let mut t = TempDb::new("preview");
        t.text("line one\nline\ttwo");
        assert_eq!(t.db.list_recent(1)[0].preview, "line one line two");
        t.text(&"x".repeat(200));
        assert_eq!(t.db.list_recent(1)[0].preview.chars().count(), 140);
    }

    #[test]
    fn update_text_replaces_plain_and_html() {
        let mut t = TempDb::new("update-text");
        t.db.insert_entry(vec![
            ("text/plain".to_string(), b"old".to_vec()),
            ("text/html".to_string(), b"<b>old</b>".to_vec()),
        ]);
        let id = t.ids()[0];
        assert!(t.db.update_text(id, "new text"));
        let mimes: Vec<String> =
            t.db.contents_all(id)
                .into_iter()
                .map(|(mime, _)| mime)
                .collect();
        assert_eq!(mimes, vec!["text/plain".to_string()]);
        assert_eq!(t.db.list_recent(1)[0].preview, "new text");
    }

    #[test]
    fn parse_file_uris_decodes_percent_escapes() {
        assert_eq!(
            parse_file_uris("file:///tmp/a%20b.txt\n# comment\n\nfile://localhost/tmp/c.txt\n"),
            vec!["/tmp/a b.txt".to_string(), "/tmp/c.txt".to_string()]
        );
        assert!(parse_file_uris("https://example.com").is_empty());
    }

    #[test]
    fn trashed_entries_leave_the_list_and_come_back_on_restore() {
        let mut t = TempDb::new("trash");
        t.text("a");
        t.text("b");
        assert!(t.db.trash_entry(2));
        assert_eq!(t.db.count(), 1);
        assert_eq!(t.db.list_trash(10).len(), 1);
        assert!(t.db.list_recent(10).iter().all(|e| e.id != 2));
        assert_eq!(t.db.list_trash(10)[0].id, 2);
        assert!(t.db.restore_entry(2));
        assert_eq!(t.db.count(), 2);
        assert!(t.db.list_trash(10).is_empty());
    }

    #[test]
    fn purge_trash_only_drops_expired_entries() {
        let mut t = TempDb::new("purge-trash");
        t.text("old");
        t.text("new");
        t.db.trash_entry(1);
        t.db.trash_entry(2);
        t.set_deleted_at(1, 40);
        t.set_deleted_at(2, 3);
        assert!(t.db.purge_trash(30));
        assert_eq!(t.ids(), vec![2]);
        assert!(t.db.purge_entry(2));
        assert!(t.ids().is_empty());
    }

    #[test]
    fn cleanup_history_leaves_trashed_entries_alone() {
        let mut t = TempDb::new("trash-keep");
        t.text("live");
        t.text("trashed");
        t.db.trash_entry(2);
        assert!(t.db.wipe());
        assert_eq!(t.ids(), vec![2]);
        assert!(t.db.empty_trash());
        assert!(t.ids().is_empty());
    }
}
