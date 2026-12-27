//! Real framed API-2 subprocess test; the Gateway is not contacted (localhost
//! resolves to loopback which the production destination guard rejects).
use serde_json::{Value, json};
use std::{io::{Read, Write}, process::{Child, ChildStdin, Command, Stdio}, sync::mpsc, thread, time::{Duration, Instant}};

struct Host {
    child: Child,
    input: ChildStdin,
    frames: mpsc::Receiver<Value>,
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Host {
    fn start(dir: &std::path::Path) -> Self {
        // CI also executes each exact packaged target via QEMU. Keep the
        // host harness native; only the child process is emulated.
        let mut command = match std::env::var_os("OPENCLAW_TEST_PLUGIN") {
            Some(binary) => {
                let emulator = std::env::var_os("OPENCLAW_TEST_EMULATOR").expect("explicit emulator for cross-test");
                let mut cmd = Command::new(emulator);
                cmd.arg(binary);
                cmd
            }
            None => Command::new(env!("CARGO_BIN_EXE_plugin")),
        };
        let mut child = command.current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().expect("spawn native plugin");
        let input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (tx, frames) = mpsc::channel();
        thread::spawn(move || {
            loop {
                let mut header = [0; 4];
                if output.read_exact(&mut header).is_err() { break; }
                let len = u32::from_le_bytes(header) as usize;
                assert!((1..=4*1024*1024).contains(&len));
                let mut bytes = vec![0; len];
                if output.read_exact(&mut bytes).is_err() { break; }
                if tx.send(serde_json::from_slice(&bytes).unwrap()).is_err() { break; }
            }
        });
        Self { child, input, frames }
    }
    fn send(&mut self, frame: Value) {
        let data = serde_json::to_vec(&frame).unwrap();
        self.input.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        self.input.write_all(&data).unwrap();
        self.input.flush().unwrap();
    }
    fn recv(&self, deadline: Instant) -> Value {
        self.frames.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("receive host RPC before deadline")
    }
}

#[test]
fn native_dialog_active_defers_then_recovers_missing_ended_event() {
    let dir = tempfile::tempdir().unwrap();
    // Recovered completed job: no need for a live OpenClaw server.
    std::fs::write(dir.path().join("jobs.json"), json!([{
        "id":"11111111-1111-4111-8111-111111111111", "origin":"wss://localhost/",
        "agent":"main", "session":"agent:main:test", "phase":"done",
        "created":1, "deadline":2, "reply":"private test answer", "detail":"ok",
        "notice_attempted":false
    }]).to_string()).unwrap();
    let mut host = Host::start(dir.path());
    host.send(json!({"id":10001,"method":"init","params":{"api":2,"settings":{
        "gateway_url":"wss://localhost", "api_token":"mock-token", "notification":"ready"
    }}}));
    let deadline = Instant::now()+Duration::from_secs(30);
    let init = host.recv(deadline);
    assert_eq!(init["id"],10001);
    assert_eq!(init["result"]["api"],2);
    // Intentionally never send dialog.ended. The first state probe will report busy.
    host.send(json!({"id":10002,"method":"event","params":{"type":"dialog.listening"}}));
    let mut probes = 0;
    loop {
        let frame = host.recv(deadline);
        match frame["method"].as_str() {
            Some("dialog.active") => {
                assert_eq!(frame["params"],json!({}));
                probes += 1;
                host.send(json!({"id":frame["id"],"result":probes==1}));
            }
            Some("say") => {
                assert!(probes>=3,"must first observe idle and wait for grace");
                let text=frame["params"]["text"].as_str().unwrap();
                assert!(text.contains("main"));
                assert!(!text.contains("private test answer"));
                host.send(json!({"id":frame["id"],"result":null}));
                break;
            }
            None => assert_eq!(frame["id"],10002), // event acknowledgment
            other => panic!("unexpected callback {other:?}"),
        }
    }
    let jobs: Value = serde_json::from_slice(&std::fs::read(dir.path().join("jobs.json")).unwrap()).unwrap();
    assert_eq!(jobs[0]["notice_attempted"],true);
    assert_eq!(jobs[0]["phase"],"done");
    assert!(host.frames.recv_timeout(Duration::from_millis(800)).is_err(),"must not resend notification");
}
