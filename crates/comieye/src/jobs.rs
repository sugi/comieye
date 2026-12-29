//! Work in short-lived processes of its own, so that its memory is returned when it ends.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use comieye_core::{book, settings::Settings};
use notify::{EventKind, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use tokio::signal::unix::{SignalKind, signal};

/// One line that a job prints for each step.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Report {
    Progress {
        done: usize,
        total: usize,
    },
    Finished {
        /// Whether anything in the library is different now.
        changes: bool,
        unreadable: Vec<String>,
        skipped: usize,
    },
    Failed {
        error: String,
    },
}

impl Report {
    pub fn print(&self) {
        println!("{}", serde_json::to_string(self).expect("plain values"));
    }
}

#[derive(Clone, Default, Serialize)]
pub struct Status {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Grows with every change, so that the UI knows when to load the list again.
    pub changes: u64,
    pub error: Option<String>,
    /// Library folders that the last scan could not read.
    pub unreadable: Vec<String>,
    /// How many names it left out, because they are not UTF-8.
    pub skipped: usize,
    #[serde(skip)]
    again: bool,
}

/// Runs `comieye COMMAND --child`. A request during a run causes one more run afterwards.
pub struct Job {
    command: &'static str,
    status: Mutex<Status>,
    /// The child ends when this pipe closes, also when this process is killed.
    child: Mutex<Option<ChildStdin>>,
    /// Requested after each run, also when nothing changed, because its own last run may not have finished.
    then: Option<Arc<Job>>,
}

impl Job {
    pub fn new(command: &'static str, then: Option<Arc<Job>>) -> Arc<Self> {
        Arc::new(Self { command, status: Mutex::default(), child: Mutex::default(), then })
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    /// For a change of the library that was made without this job.
    pub fn note_change(&self) {
        self.status.lock().unwrap().changes += 1;
    }

    pub fn request(self: &Arc<Self>) {
        let mut s = self.status.lock().unwrap();
        if s.running {
            s.again = true;
            return;
        }
        s.running = true;
        let job = self.clone();
        std::thread::spawn(move || {
            loop {
                if let Err(e) = job.run() {
                    job.status.lock().unwrap().error = Some(e);
                }
                if let Some(next) = &job.then {
                    next.request();
                }
                let mut s = job.status.lock().unwrap();
                s.running = s.again;
                if !std::mem::take(&mut s.again) {
                    return;
                }
            }
        });
    }

    fn run(&self) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("cannot run comieye {}: {e}", self.command);
        let mut child = Command::new(this_program().map_err(failed)?)
            .arg0("comieye")
            .args([self.command, "--child"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        *self.child.lock().unwrap() = child.stdin.take();
        let mut result = Err(format!("comieye {} ended early", self.command));
        for line in BufReader::new(child.stdout.take().expect("piped")).lines().map_while(Result::ok) {
            let mut s = self.status.lock().unwrap();
            match serde_json::from_str(&line) {
                Ok(Report::Progress { done, total }) => {
                    (s.done, s.total) = (done, total);
                    s.changes += 1;
                }
                Ok(Report::Finished { changes, unreadable, skipped }) => {
                    (s.done, s.total, s.error) = (0, 0, None);
                    (s.unreadable, s.skipped) = (unreadable, skipped);
                    s.changes += changes as u64;
                    result = Ok(());
                }
                Ok(Report::Failed { error }) => result = Err(error),
                Err(_) => eprintln!("{line}"),
            }
        }
        *self.child.lock().unwrap() = None;
        let _ = child.wait();
        result
    }

    /// Sends one line to the child. Does nothing when none is running.
    pub fn tell(&self, line: &str) {
        if let Some(c) = &mut *self.child.lock().unwrap() {
            let _ = writeln!(c, "{line}");
        }
    }
}

fn this_program() -> std::io::Result<PathBuf> {
    // Still this program after an update has replaced its file.
    if cfg!(target_os = "linux") { Ok("/proc/self/exe".into()) } else { std::env::current_exe() }
}

/// Ends this process when standard input closes, which the system does even if the parent is killed.
pub fn end_with_parent() {
    listen_to_parent(|_| {});
}

/// The same, and calls `heard` with each line that the parent sends.
pub fn listen_to_parent(heard: impl Fn(&str) + Send + 'static) {
    std::thread::spawn(move || {
        let mut line = Vec::new();
        while std::io::stdin().lock().read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            heard(&String::from_utf8_lossy(&line));
            line.clear();
        }
        book::remove_own();
        std::process::exit(0);
    });
}

/// Waits until a terminal or the system asks this process to end.
pub async fn told_to_end() {
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => tokio::select! { _ = terminate.recv() => (), _ = tokio::signal::ctrl_c() => () },
        Err(_) => drop(tokio::signal::ctrl_c().await),
    }
}

/// Ends this process when a terminal or the system asks for it, without leaving unpacked books behind.
pub fn end_on_signals() {
    std::thread::spawn(|| {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        runtime.block_on(async {
            told_to_end().await;
            book::remove_own();
            std::process::exit(130);
        });
    });
}

const QUIET: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(30);
/// How often to look for folders that were added to the settings, and disks that were mounted.
const FOLDERS: Duration = Duration::from_secs(10);

/// The library folders, each with what is mounted there at the moment.
fn folders(settings: &Path) -> Option<HashMap<PathBuf, (u64, u64)>> {
    let roots = Settings::load(settings).ok()?.library.roots;
    Some(roots.into_iter().filter_map(|r| fs::metadata(&r).ok().map(|m| (r, (m.dev(), m.ino())))).collect())
}

/// Asks for a scan at the start, and after files in the library change. Waits for a quiet moment, because copying
/// causes many events.
pub fn watch(settings: PathBuf, scan: Arc<Job>) {
    if Settings::load(&settings).is_ok_and(|s| !s.library.roots.is_empty()) {
        scan.request();
    }
    std::thread::spawn(move || {
        let (tx, rx) = mpsc::channel();
        let changed = move |e: notify::Result<notify::Event>| {
            if !matches!(e, Ok(notify::Event { kind: EventKind::Access(_), .. })) {
                let _ = tx.send(());
            }
        };
        let mut watcher = match notify::recommended_watcher(changed) {
            Ok(w) => w,
            Err(e) => return eprintln!("changes in the library are not noticed until the next scan: {e}"),
        };
        let mut watched = HashMap::new();
        let mut first = true;
        loop {
            if let Some(now) = folders(&settings)
                && now != watched
            {
                for r in watched.keys().filter(|r| now.get(*r) != watched.get(*r)) {
                    let _ = watcher.unwatch(r);
                }
                for r in now.keys().filter(|r| now.get(*r) != watched.get(*r)) {
                    if let Err(e) = watcher.watch(r, RecursiveMode::Recursive) {
                        eprintln!("changes in {} are not noticed until the next scan: {e}", r.display());
                    }
                }
                watched = now;
                if !first {
                    scan.request();
                }
            }
            first = false;
            match rx.recv_timeout(FOLDERS) {
                Ok(()) => {
                    let start = Instant::now();
                    while start.elapsed() < LONGEST && rx.recv_timeout(QUIET).is_ok() {}
                    scan.request();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}
