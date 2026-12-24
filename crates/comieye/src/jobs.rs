//! Work in short-lived processes of its own, so that its memory is returned when it ends.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use comieye_core::book;
use notify::{EventKind, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};

/// One line that a job prints for each step.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Report {
    Progress {
        done: usize,
        total: usize,
    },
    /// Whether anything in the library is different now.
    Finished {
        changes: bool,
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
    #[serde(skip)]
    again: bool,
}

/// Runs `comieye COMMAND --child`. A request during a run causes one more run afterwards.
pub struct Job {
    command: &'static str,
    status: Mutex<Status>,
    /// The child ends when this pipe closes, also when this process is killed.
    child: Mutex<Option<ChildStdin>>,
    /// Called after each run with whether there were changes.
    finished: Box<dyn Fn(bool) + Send + Sync>,
}

impl Job {
    pub fn new(command: &'static str, finished: impl Fn(bool) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            command,
            status: Mutex::default(),
            child: Mutex::default(),
            finished: Box::new(finished),
        })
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
                let changes = job.run().unwrap_or_else(|e| {
                    job.status.lock().unwrap().error = Some(e);
                    false
                });
                (job.finished)(changes);
                let mut s = job.status.lock().unwrap();
                s.running = s.again;
                if !std::mem::take(&mut s.again) {
                    return;
                }
            }
        });
    }

    fn run(&self) -> Result<bool, String> {
        let failed = |e: std::io::Error| format!("cannot run comieye {}: {e}", self.command);
        // Still this program after an update has replaced its file.
        let mut child = Command::new("/proc/self/exe")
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
                Ok(Report::Finished { changes }) => {
                    (s.done, s.total, s.error) = (0, 0, None);
                    s.changes += changes as u64;
                    result = Ok(changes);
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

const QUIET: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(30);

/// Asks for a scan after files in the library change. Waits for a quiet moment, because copying causes many events.
pub fn watch(roots: Vec<PathBuf>, scan: Arc<Job>) {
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
        for r in &roots {
            if let Err(e) = watcher.watch(r, RecursiveMode::Recursive) {
                eprintln!("changes in {} are not noticed until the next scan: {e}", r.display());
            }
        }
        while rx.recv().is_ok() {
            let first = Instant::now();
            while first.elapsed() < LONGEST && rx.recv_timeout(QUIET).is_ok() {}
            scan.request();
        }
    });
}
