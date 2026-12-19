use std::io::Write;
use std::sync::OnceLock;

use serde_json::Value;

static PREFIX: OnceLock<String> = OnceLock::new();

pub fn enable(prefix: &str) {
    let _ = PREFIX.set(prefix.to_owned());
}

pub fn report(line: &Value) {
    let Some(prefix) = PREFIX.get() else {
        return;
    };
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{prefix}{line}");
    let _ = out.flush();
}
