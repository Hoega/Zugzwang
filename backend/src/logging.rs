//! Log output (K06-01). `LOG_FORMAT=json`: one JSON object per line, no ANSI, for
//! Loki. Anything else: the human-readable format, for `task backend:run`.
//! Never log a session token, its hash, a password or an e-mail.

use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::EnvFilter;

pub fn init() {
    let json = std::env::var("LOG_FORMAT").is_ok_and(|v| v.eq_ignore_ascii_case("json"));
    tracing::subscriber::set_global_default(subscriber(json, std::io::stdout))
        .expect("tracing subscriber already set");
}

fn subscriber<W>(json: bool, writer: W) -> Box<dyn tracing::Subscriber + Send + Sync>
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer);
    if json {
        Box::new(builder.json().with_ansi(false).finish())
    } else {
        Box::new(builder.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);

    impl Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Buf {
        type Writer = Buf;
        fn make_writer(&'a self) -> Buf {
            self.clone()
        }
    }

    fn capture(json: bool) -> String {
        let buf = Buf::default();
        tracing::subscriber::with_default(subscriber(json, buf.clone()), || {
            tracing::info!(user_count = 3, "hello from the test");
            tracing::warn!("second line");
        });
        let bytes = buf.0.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn json_lines_are_valid_json_without_ansi() {
        let out = capture(true);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(!out.contains('\x1b'));
        for line in lines {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(v["level"].is_string());
            assert!(v["target"].is_string());
            assert!(v["fields"]["message"].is_string());
            assert!(v["timestamp"].is_string());
        }
    }

    #[test]
    fn default_is_human_readable() {
        let out = capture(false);
        assert!(out.contains("hello from the test"));
        assert!(serde_json::from_str::<serde_json::Value>(out.lines().next().unwrap()).is_err());
    }
}
