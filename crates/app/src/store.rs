//! Canvases and settings on disk, one JSON file each.

use agentix_core::{agent::Provider, model::Canvas};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// An agent session belongs to the folder and the instructions it was started with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub cwd: PathBuf,
    /// Hash of the guide. Claude keeps the old one for as long as it resumes a session.
    pub guide: u64,
}

impl Session {
    pub fn new(id: String, cwd: PathBuf) -> Self {
        let guide = guide_hash();
        Self { id, cwd, guide }
    }

    pub fn fits(&self, cwd: &Path) -> bool {
        self.cwd == cwd && self.guide == guide_hash()
    }
}

fn guide_hash() -> u64 {
    let mut hasher = DefaultHasher::new();
    agentix_core::GUIDE.hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// Milliseconds since 1970.
    #[serde(default)]
    pub modified: u64,
    #[serde(default)]
    pub sessions: HashMap<Provider, Session>,
    pub canvas: Canvas,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profiles: crate::profiles::Book,
    pub name_confirmed: bool,
    pub dark_mode: bool,
    pub solo_start: bool,
    pub canvas_order: Vec<String>,
    pub provider: Provider,
    /// Providers without an entry use the CLI's own default.
    pub models: HashMap<Provider, String>,
    /// Remember the override per provider and model. The empty key means the CLI default.
    pub efforts: HashMap<Provider, HashMap<String, String>>,
    /// Folder the agent may read, if the user chose one.
    pub folder: Option<PathBuf>,
    pub last: Option<String>,
    pub views: HashMap<String, [f32; 3]>,
    pub window: Option<Placement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub title: Option<String>,
    pub modified: u64,
}

#[derive(Default)]
struct HeadCache {
    generation: u64,
    entries: HashMap<PathBuf, (SystemTime, u64, Entry)>,
}

pub struct Store {
    dir: PathBuf,
    // Reopening the sidebar should not deserialize every unchanged canvas.
    heads: Mutex<HeadCache>,
    next: AtomicU64,
    /// Latest version written per file, so a slow older write cannot win.
    written: Mutex<HashMap<PathBuf, u64>>,
    /// Held while running. A second window must not reopen the same canvas.
    lock: Option<File>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_millis() as u64)
}

impl Store {
    pub fn open() -> Self {
        let dir = std::env::var_os("AGENTIX_DATA")
            .map(PathBuf::from)
            .or_else(|| dirs::data_dir().map(|dir| dir.join("Agentix")))
            .unwrap_or_else(|| PathBuf::from("Agentix"));
        Self::at(dir)
    }

    pub fn at(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(dir.join("canvases"));
        let lock = File::create(dir.join("lock"))
            .ok()
            .filter(|file| file.try_lock().is_ok());
        Self {
            dir,
            heads: Mutex::default(),
            next: AtomicU64::new(1),
            written: Mutex::default(),
            lock,
        }
    }

    /// Whether this is the only running instance.
    pub fn is_first(&self) -> bool {
        self.lock.is_some()
    }

    /// Empty folder agents work in when the user chose none.
    pub fn workspace(&self) -> PathBuf {
        let dir = self.dir.join("workspace");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn assets(&self) -> PathBuf {
        self.dir.join("assets")
    }

    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    fn canvas_path(&self, id: &str) -> PathBuf {
        self.dir.join("canvases").join(format!("{id}.json"))
    }

    pub fn settings(&self) -> Settings {
        read(&self.settings_path()).unwrap_or_default()
    }

    pub fn save_settings(&self, version: u64, settings: &Settings) -> io::Result<()> {
        if !self.is_first() {
            // A secondary window starts empty and must not replace the primary session.
            let primary = self.settings();
            let mut merged = settings.clone();
            merged.last = primary.last;
            merged.window = primary.window;
            merged.views = primary.views;
            return self.write(self.settings_path(), version, &merged);
        }
        self.write(self.settings_path(), version, settings)
    }

    pub fn new_id(&self) -> String {
        let mut id = now();
        while self.canvas_path(&id.to_string()).exists() {
            id += 1;
        }
        id.to_string()
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Entry> {
        #[derive(Deserialize)]
        struct Head {
            #[serde(default)]
            modified: u64,
            canvas: Title,
        }
        #[derive(Deserialize)]
        struct Title {
            title: Option<String>,
        }
        // Never block a foreground save on a directory scan. A newer scan or
        // write invalidates this snapshot while it is being populated.
        let (generation, mut previous) = {
            let mut cache = self.heads.lock().unwrap();
            cache.generation += 1;
            (cache.generation, std::mem::take(&mut cache.entries))
        };
        let mut heads = HashMap::with_capacity(previous.len());
        let mut entries: Vec<_> = fs::read_dir(self.dir.join("canvases"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                if path.extension()? != "json" {
                    return None;
                }
                let stamp = file
                    .metadata()
                    .ok()
                    .and_then(|m| Some((m.modified().ok()?, m.len())));
                if let Some(cached) = previous.remove(&path)
                    && stamp == Some((cached.0, cached.1))
                {
                    let entry = cached.2.clone();
                    heads.insert(path, cached);
                    return Some(entry);
                }
                // A background indexer never renames a potentially replaced file.
                let head: Head = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
                let entry = Entry {
                    id: path.file_stem()?.to_str()?.to_owned(),
                    title: head.canvas.title,
                    modified: head.modified,
                };
                if let Some((time, len)) = stamp {
                    heads.insert(path, (time, len, entry.clone()));
                }
                Some(entry)
            })
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.modified));
        let mut cache = self.heads.lock().unwrap();
        if cache.generation == generation {
            cache.entries = heads;
        }
        entries
    }

    pub fn load(&self, id: &str) -> Option<Document> {
        read(&self.canvas_path(id))
    }

    pub fn save(&self, id: &str, version: u64, document: &Document) -> io::Result<()> {
        let path = self.canvas_path(id);
        self.write(path.clone(), version, document)?;
        self.invalidate_head(&path);
        Ok(())
    }

    fn invalidate_head(&self, path: &Path) {
        let mut cache = self.heads.lock().unwrap();
        cache.generation += 1;
        cache.entries.remove(path);
    }

    pub fn delete(&self, id: &str) -> io::Result<()> {
        let path = self.canvas_path(id);
        let version = self.version();
        let mut written = self.written.lock().unwrap();
        written.insert(path.clone(), version);
        self.invalidate_head(&path);
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Take one when copying the data to save, so writes can finish in any order.
    pub fn version(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    fn write(&self, path: PathBuf, version: u64, value: &impl Serialize) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(value)?;
        let mut written = self.written.lock().unwrap();
        if written.get(&path).is_some_and(|&last| last > version) {
            return Ok(());
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = File::create(&temp)?;
        file.write_all(&json)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &path)?;
        written.insert(path, version);
        Ok(())
    }
}

/// A file that cannot be understood is renamed, so nothing overwrites it.
fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            let aside = (0..)
                .map(|n| path.with_extension(format!("json.corrupt-{}", now() + n)))
                .find(|p| !p.exists())?;
            eprintln!("{} ist beschädigt: {error}", path.display());
            let _ = fs::rename(path, aside);
            None
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use agentix_core::model::Block;

    /// A store in its own temporary folder, removed afterwards.
    pub struct Temp(pub PathBuf);
    impl Temp {
        pub fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            Self(std::env::temp_dir().join(format!("agentix-test-{}-{n}", std::process::id())))
        }
        pub fn store(&self) -> Store {
            Store::at(self.0.clone())
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn document(title: &str) -> Document {
        Document {
            modified: 5,
            sessions: HashMap::from([(Provider::Codex, Session::new("s".into(), "C:/x".into()))]),
            canvas: Canvas {
                title: Some(title.into()),
                blocks: vec![Block {
                    id: "a".into(),
                    body: "Grüße".into(),
                    ..Default::default()
                }],
            },
        }
    }

    #[test]
    fn documents_survive_a_round_trip() {
        let temp = Temp::new();
        let store = temp.store();
        store.save("1", store.version(), &document("Eins")).unwrap();
        assert_eq!(store.load("1"), Some(document("Eins")));
        assert_eq!(store.list()[0].title.as_deref(), Some("Eins"));
        store.delete("1").unwrap();
        assert!(store.list().is_empty());
    }

    #[test]
    fn older_versions_never_win() {
        let temp = Temp::new();
        let store = temp.store();
        let (old, new) = (store.version(), store.version());
        store.save("1", new, &document("neu")).unwrap();
        store.save("1", old, &document("alt")).unwrap();
        assert_eq!(store.load("1"), Some(document("neu")));
        let late = store.version();
        store.delete("1").unwrap();
        store.save("1", late, &document("neu")).unwrap();
        assert!(store.load("1").is_none());
    }

    #[test]
    fn corrupt_files_are_kept_aside() {
        let temp = Temp::new();
        let store = temp.store();
        fs::write(store.canvas_path("1"), "{kaputt").unwrap();
        fs::write(store.settings_path(), "nein").unwrap();
        assert!(store.load("1").is_none());
        assert_eq!(store.settings(), Settings::default());
        store.save("1", store.version(), &document("neu")).unwrap();
        let kept = fs::read_dir(temp.0.join("canvases"))
            .unwrap()
            .flatten()
            .find(|f| f.file_name().to_string_lossy().contains("corrupt"))
            .unwrap();
        assert_eq!(fs::read_to_string(kept.path()).unwrap(), "{kaputt");
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn sessions_need_the_same_folder_and_guide() {
        let session = Session::new("s".into(), "C:/x".into());
        assert!(session.fits(Path::new("C:/x")));
        assert!(!session.fits(Path::new("C:/y")));
        let old = Session {
            guide: 1,
            ..session
        };
        assert!(!old.fits(Path::new("C:/x")));
    }

    #[test]
    fn a_second_instance_is_noticed() {
        let temp = Temp::new();
        let first = temp.store();
        assert!(first.is_first());
        let secondary = temp.store();
        assert!(!secondary.is_first());
        let initial = Settings {
            last: Some("one".into()),
            ..Default::default()
        };
        first.save_settings(first.version(), &initial).unwrap();
        secondary
            .save_settings(secondary.version(), &Settings::default())
            .unwrap();
        assert_eq!(first.settings().last, initial.last);
        drop(secondary);
        drop(first);
        assert!(temp.store().is_first());
    }
}
