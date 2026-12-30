use serde::{Deserialize, Serialize};
use std::{fs, io::{self, Write}, os::unix::fs::OpenOptionsExt, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};
use uuid::Uuid;
use tokio::sync::watch;

pub fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64 }
pub fn private_write(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".openclaw-{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        // Persist the directory entry as well as file contents.
        fs::File::open(dir)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() { let _ = fs::remove_file(tmp); }
    result
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase { Queued, Uncertain, Running, Done, Failed, Unobserved, Cancelled }
impl Phase {
    pub fn active(&self) -> bool { matches!(self, Self::Queued | Self::Uncertain | Self::Running) }
    pub fn terminal(&self) -> bool { !self.active() }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub origin: String,
    pub agent: String,
    pub session: String,
    pub phase: Phase,
    pub created: u64,
    pub deadline: u64,
    #[serde(default)]
    pub sent_at: Option<u64>,
    pub accepted_at: Option<u64>,
    pub completed_at: Option<u64>,
    pub reply: Option<String>,
    #[serde(default)]
    pub reply_truncated: bool,
    pub detail: String,
    pub notice_attempted: bool,
    // An opt-out survives a restart and later changes to the notification mode.
    // It does not consume a ticket for a reply inside the original conversation.
    #[serde(default)]
    pub notice_suppressed: bool,
    #[serde(default)]
    pub unknown_acknowledged: bool,
    // Messages are RAM-only. A restart cannot submit an unacknowledged queue item.
    #[serde(skip)]
    pub message: Option<String>,
}
#[derive(Clone)]
pub struct Journal { path: PathBuf, pub jobs: Vec<Job>, changes: watch::Sender<()> }
impl Journal {
    pub fn subscribe(&self) -> watch::Receiver<()> { self.changes.subscribe() }
    pub fn signal(&self) { self.changes.send_replace(()); }
    pub fn suppress_notices(&mut self, origin: &str) -> Result<(), String> {
        if self.jobs.iter().any(|j| j.origin == origin && !j.notice_suppressed) {
            self.change(|jobs| {
                for j in jobs.iter_mut().filter(|j| j.origin == origin) {
                    j.notice_suppressed = true;
                }
            })?;
        }
        Ok(())
    }
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let mut jobs: Vec<Job> = match fs::read(&path) {
            Ok(raw) => serde_json::from_slice(&raw).map_err(|_| "Журнал задач повреждён; не запускаю задания")?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err("Не удалось прочитать журнал задач".into())
        };
        if jobs.len() > 32 { return Err("Журнал задач превышает допустимый размер".into()); }
        for j in &mut jobs {
            if j.phase == Phase::Queued {
                j.phase = Phase::Cancelled;
                j.detail = "Перезапуск до отправки; задача не была отправлена".into();
                j.notice_attempted = true;
            }
        }
        let journal = Self { path, jobs, changes: watch::channel(()).0 };
        journal.persist(&journal.jobs)?;
        Ok(journal)
    }
    fn persist(&self, jobs: &[Job]) -> Result<(), String> {
        let bytes = serde_json::to_vec(jobs).map_err(|_| "Не удалось сериализовать журнал")?;
        private_write(&self.path, &bytes).map_err(|_| "Не удалось сохранить журнал; новых отправок не будет".into())
    }
    // Commit disk first, then replace live state. Any send must be preceded by this.
    pub fn change<R>(&mut self, f: impl FnOnce(&mut Vec<Job>) -> R) -> Result<R, String> {
        let mut draft = self.jobs.clone();
        let value = f(&mut draft);
        self.persist(&draft)?;
        self.jobs = draft;
        self.signal();
        Ok(value)
    }
    pub fn find_mut<'a>(jobs: &'a mut [Job], id: &str) -> Option<&'a mut Job> {
        jobs.iter_mut().find(|j| j.id == id)
    }
}
pub fn cap_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(max).collect()
}
