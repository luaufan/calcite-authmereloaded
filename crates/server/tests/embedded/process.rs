use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

const VARIABLE: &str = "CALCITE_EMBEDDED";
const DISCOVERY_VARIABLE: &str = "MINECRAFT_API_DISCOVERY_HOST";
const PREFIX: &str = "\u{1e}calcite ";
const EXIT_POLL: Duration = Duration::from_millis(100);

pub struct Embedded {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<String>,
    lines: Vec<String>,
}

impl Embedded {
    pub fn start(dir: &Path, launch: &Value, discovery: &str) -> Embedded {
        let mut child = Command::new(env!("CARGO_BIN_EXE_calcite-server"))
            .args(["--nogui", "--universe", "saves", "--world", "world"])
            .current_dir(dir)
            .env(VARIABLE, launch.to_string())
            .env(DISCOVERY_VARIABLE, discovery)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the server binary starts");
        let input = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, output) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                eprintln!("embedded> {line}");
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        Embedded { child, input, output, lines: Vec::new() }
    }

    pub fn mark(&self) -> usize {
        self.lines.len()
    }

    pub fn log(&mut self, from: usize, text: &str, timeout: Duration) -> String {
        self.wait(from, timeout, |line| !line.starts_with(PREFIX) && line.contains(text))
            .unwrap_or_else(|| panic!("no log line with {text:?} within {timeout:?}"))
    }

    pub fn machine(&mut self, from: usize, kind: &str, timeout: Duration) -> Value {
        let line = self
            .wait(from, timeout, |line| machine_line(line).is_some_and(|value| value["type"] == kind))
            .unwrap_or_else(|| panic!("no {kind} machine line within {timeout:?}"));
        machine_line(&line).expect("matched a machine line")
    }

    pub fn machine_lines(&self, kind: &str) -> Vec<Value> {
        self.lines.iter().filter_map(|line| machine_line(line)).filter(|value| value["type"] == kind).collect()
    }

    pub fn logged(&self, text: &str) -> bool {
        self.lines.iter().any(|line| !line.starts_with(PREFIX) && line.contains(text))
    }

    pub fn send(&mut self, message: &Value) {
        let input = self.input.as_mut().expect("stdin is still open");
        writeln!(input, "{message}").expect("control line sent");
        input.flush().expect("control line flushed");
    }

    pub fn close_input(&mut self) {
        self.input = None;
    }

    pub fn wait_exit(&mut self, timeout: Duration) -> ExitStatus {
        let deadline = Instant::now() + timeout;
        loop {
            self.drain();
            if let Some(status) = self.child.try_wait().expect("the child can be polled") {
                while let Ok(line) = self.output.recv_timeout(EXIT_POLL) {
                    self.lines.push(line);
                }
                return status;
            }
            assert!(Instant::now() < deadline, "the server did not exit within {timeout:?}");
            thread::sleep(EXIT_POLL);
        }
    }

    fn drain(&mut self) {
        while let Ok(line) = self.output.try_recv() {
            self.lines.push(line);
        }
    }

    fn wait(&mut self, from: usize, timeout: Duration, matches: impl Fn(&str) -> bool) -> Option<String> {
        let deadline = Instant::now() + timeout;
        let mut checked = from;
        loop {
            if let Some(found) = self.lines[checked..].iter().find(|line| matches(line)) {
                return Some(found.clone());
            }
            checked = self.lines.len();
            let left = deadline.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(line) => self.lines.push(line),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

impl Drop for Embedded {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn machine_line(line: &str) -> Option<Value> {
    serde_json::from_str(line.strip_prefix(PREFIX)?).ok()
}
