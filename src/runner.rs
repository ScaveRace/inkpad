//! Runs a code block on this computer and collects its output.
//! The code is written to a temp folder, compiled if needed, then run
//! with a time limit. Output is streamed into `Shared` from background
//! threads so the window never freezes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RUN_LIMIT: Duration = Duration::from_secs(10);
const COMPILE_LIMIT: Duration = Duration::from_secs(60);
const MAX_OUTPUT: usize = 200_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    C,
    Rust,
    Python,
    Bash,
    Js,
}

impl Lang {
    pub fn from_fence(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "c" | "h" => Some(Self::C),
            "rust" | "rs" => Some(Self::Rust),
            "python" | "py" | "python3" => Some(Self::Python),
            "bash" | "sh" | "shell" | "zsh" => Some(Self::Bash),
            "js" | "javascript" | "node" => Some(Self::Js),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::C => "C",
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::Bash => "Bash",
            Self::Js => "JavaScript",
        }
    }
}

#[derive(Default)]
pub struct Shared {
    /// (is_stderr, text) chunks in arrival order
    pub chunks: Vec<(bool, String)>,
    pub size: usize,
    pub summary: Option<String>,
    pub done: bool,
    pub cancel: bool,
}

impl Shared {
    fn push(&mut self, err: bool, text: String) {
        if self.size > MAX_OUTPUT {
            return;
        }
        self.size += text.len();
        if self.size > MAX_OUTPUT {
            self.chunks.push((true, "\n[output cut off]\n".into()));
            return;
        }
        match self.chunks.last_mut() {
            Some((e, t)) if *e == err => t.push_str(&text),
            _ => self.chunks.push((err, text)),
        }
    }
}

pub struct Run {
    pub lang: Lang,
    pub started: Instant,
    pub shared: Arc<Mutex<Shared>>,
}

impl Run {
    pub fn start(lang: Lang, code: String, stdin: String) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let s = shared.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let summary = match execute(lang, &code, &stdin, &s) {
                Ok(code) => format!("exit {code} · {:.2}s", started.elapsed().as_secs_f32()),
                Err(e) => e,
            };
            let mut g = s.lock().unwrap();
            g.summary = Some(summary);
            g.done = true;
        });
        Self { lang, started: Instant::now(), shared }
    }

    pub fn stop(&self) {
        self.shared.lock().unwrap().cancel = true;
    }
}

static RUN_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A fresh folder per run, so two runs never overwrite each other.
fn work_dir() -> PathBuf {
    let n = RUN_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("inkpad-run-{}-{n}", std::process::id()))
}

fn execute(lang: Lang, code: &str, stdin: &str, s: &Arc<Mutex<Shared>>) -> Result<i32, String> {
    let dir = work_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create temp folder: {e}"))?;
    let exe = dir.join(if cfg!(windows) { "prog.exe" } else { "prog" });

    let result = (|| {
    let (file, compile, run): (&str, Option<Command>, Command) = match lang {
        Lang::C => {
            let mut c = Command::new("cc");
            c.args(["-Wall", "-Wextra", "-g", "main.c", "-o"]).arg(&exe).arg("-lm");
            ("main.c", Some(c), Command::new(&exe))
        }
        Lang::Rust => {
            let mut c = Command::new("rustc");
            c.args(["--edition", "2021", "main.rs", "-o"]).arg(&exe);
            ("main.rs", Some(c), Command::new(&exe))
        }
        Lang::Python => {
            let mut r = Command::new(if cfg!(windows) { "python" } else { "python3" });
            r.arg("main.py");
            ("main.py", None, r)
        }
        Lang::Bash => {
            let mut r = Command::new("bash");
            r.arg("main.sh");
            ("main.sh", None, r)
        }
        Lang::Js => {
            let mut r = Command::new("node");
            r.arg("main.js");
            ("main.js", None, r)
        }
    };
    std::fs::write(dir.join(file), code).map_err(|e| format!("Could not write code: {e}"))?;

    if let Some(mut c) = compile {
        c.current_dir(&dir);
        let status = run_proc(c, "", COMPILE_LIMIT, &dir, s)?;
        if status != 0 {
            return Err(format!("compile failed (exit {status})"));
        }
    }
    let mut r = run;
    r.current_dir(&dir);
    run_proc(r, stdin, RUN_LIMIT, &dir, s)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn run_proc(mut cmd: Command, stdin: &str, limit: Duration, _dir: &Path, s: &Arc<Mutex<Shared>>) -> Result<i32, String> {
    let program = cmd.get_program().to_string_lossy().to_string();
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("`{program}` is not installed or not on your PATH"),
            _ => format!("Could not start `{program}`: {e}"),
        })?;

    if let Some(mut i) = child.stdin.take() {
        let input = stdin.to_string();
        std::thread::spawn(move || {
            let _ = i.write_all(input.as_bytes());
        });
    }
    let readers: Vec<_> = [(false, child.stdout.take().map(|x| Box::new(x) as Box<dyn Read + Send>)), (true, child.stderr.take().map(|x| Box::new(x) as Box<dyn Read + Send>))]
        .into_iter()
        .filter_map(|(err, pipe)| pipe.map(|p| (err, p)))
        .map(|(err, mut pipe)| {
            let s = s.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = pipe.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    s.lock().unwrap().push(err, String::from_utf8_lossy(&buf[..n]).to_string());
                }
            })
        })
        .collect();

    let start = Instant::now();
    let status = loop {
        if let Ok(Some(st)) = child.try_wait() {
            break st.code().unwrap_or(-1);
        }
        if s.lock().unwrap().cancel {
            let _ = child.kill();
            let _ = child.wait();
            s.lock().unwrap().push(true, "\n[stopped]\n".into());
            break -1;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            s.lock().unwrap().push(true, format!("\n[killed after {}s — infinite loop, or waiting for input?]\n", limit.as_secs()));
            break -1;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    for r in readers {
        let _ = r.join();
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_sync(lang: Lang, code: &str, input: &str) -> (String, String) {
        let r = Run::start(lang, code.into(), input.into());
        while !r.shared.lock().unwrap().done {
            std::thread::sleep(Duration::from_millis(20));
        }
        let g = r.shared.lock().unwrap();
        let out: String = g.chunks.iter().map(|(_, t)| t.as_str()).collect();
        (out, g.summary.clone().unwrap_or_default())
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs cc, bash and python3")]
    fn c_with_input() {
        let code = "#include <stdio.h>\n#include <string.h>\nint main(void){char t[100];fgets(t,sizeof t,stdin);t[strcspn(t,\"\\n\")]=0;printf(\"[%s]\\n\",t);return 0;}";
        let (out, sum) = run_sync(Lang::C, code, "hello\n");
        assert!(out.contains("[hello]"), "{out}");
        assert!(sum.starts_with("exit 0"), "{sum}");
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs cc, bash and python3")]
    fn compile_error() {
        let (out, sum) = run_sync(Lang::C, "int main(void){ return 0 }", "");
        assert!(sum.contains("compile failed"), "{sum}");
        assert!(out.contains("error"), "{out}");
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs cc, bash and python3")]
    fn python_and_bash() {
        let (out, _) = run_sync(Lang::Python, "print(6*7)", "");
        assert!(out.contains("42"));
        let (out, _) = run_sync(Lang::Bash, "echo hi from bash", "");
        assert!(out.contains("hi from bash"));
    }
}
