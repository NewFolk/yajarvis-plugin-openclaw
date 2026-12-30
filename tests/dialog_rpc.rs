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

fn recovered_job(dir:&std::path::Path){
    std::fs::write(dir.join("jobs.json"),json!([{
        "id":"11111111-1111-4111-8111-111111111111","origin":"wss://localhost/",
        "agent":"main","session":"agent:main:test","phase":"done","created":1,"deadline":2,
        "reply":"private test answer","detail":"ok","notice_attempted":false
    }]).to_string()).unwrap();
}

#[test]
fn new_core_announcement_respects_quiet_hours_and_reports_completion(){
    let dir=tempfile::tempdir().unwrap();recovered_job(dir.path());
    let mut host=Host::start(dir.path());
    host.send(json!({"id":10001,"method":"init","params":{"api":2,"info":{"dialog_prompt":true},"settings":{
        "gateway_url":"wss://localhost","api_token":"mock-token","notification":"ready","notification_delivery":"announce",
        "quiet_hours_enabled":true,"quiet_from":"23:00","quiet_to":"08:00"
    }}}));
    let deadline=Instant::now()+Duration::from_secs(25);assert_eq!(host.recv(deadline)["result"]["api"],2);
    loop{
        let frame=host.recv(deadline);
        match frame["method"].as_str(){
            Some("dialog.active")=>host.send(json!({"id":frame["id"],"result":false})),
            Some("dialog.announce")=>{
                assert_eq!(frame["params"]["quiet_hours"],json!({"from":"23:00","to":"08:00"}));
                assert_eq!(frame["params"]["respect_night"],true);
                assert!(!frame["params"]["text"].as_str().unwrap().contains("private test answer"));
                host.send(json!({"id":frame["id"],"result":true}));break;
            }
            other=>panic!("unexpected callback {other:?}"),
        }
    }
    assert!(host.frames.recv_timeout(Duration::from_millis(800)).is_err());
}

#[test]
fn new_dialog_permission_refusal_falls_back_to_announce_not_say(){
    let dir=tempfile::tempdir().unwrap();recovered_job(dir.path());
    let mut host=Host::start(dir.path());
    host.send(json!({"id":10001,"method":"init","params":{"api":2,"info":{"dialog_prompt":true},"settings":{
        "gateway_url":"wss://localhost","api_token":"mock-token","notification":"ready","notification_delivery":"dialog"
    }}}));
    let deadline=Instant::now()+Duration::from_secs(25);assert_eq!(host.recv(deadline)["result"]["api"],2);
    let mut starts=0;
    loop {
        let frame=host.recv(deadline);
        match frame["method"].as_str(){
            Some("dialog.active")=>host.send(json!({"id":frame["id"],"result":false})),
            Some("dialog.start")=>{
                starts+=1;assert_eq!(starts,1);assert!(!frame["params"]["text"].as_str().unwrap().contains("private test answer"));
                assert!(frame["params"].get("prompt").is_none());
                host.send(json!({"id":frame["id"],"result":{"ok":false,"reason":"permission_denied"}}));
            }
            Some("dialog.announce")=>{assert_eq!(starts,1);host.send(json!({"id":frame["id"],"result":false}));break;}
            other=>panic!("unexpected callback {other:?}"),
        }
    }
    assert!(host.frames.recv_timeout(Duration::from_millis(800)).is_err());
}

#[test]
fn reading_result_while_start_is_pending_cancels_fallback_speech() {
    let dir=tempfile::tempdir().unwrap();
    recovered_job(dir.path());
    let mut host=Host::start(dir.path());
    host.send(json!({"id":10001,"method":"init","params":{"api":2,"info":{"dialog_prompt":true},"settings":{
        "gateway_url":"wss://localhost","api_token":"mock-token","notification":"summary","notification_delivery":"dialog"
    }}}));
    let deadline=Instant::now()+Duration::from_secs(15);
    assert_eq!(host.recv(deadline)["result"]["api"],2);
    let active=host.recv(deadline);
    assert_eq!(active["method"],"dialog.active");
    host.send(json!({"id":active["id"],"result":false}));
    let start=host.recv(deadline);
    assert_eq!(start["method"],"dialog.start");
    host.send(json!({"id":10002,"method":"tool","params":{"name":"openclaw_result","arguments":{}}}));
    assert_eq!(host.recv(deadline)["result"]["result"],"private test answer");
    host.send(json!({"id":start["id"],"result":{"ok":false,"reason":"permission_denied"}}));
    assert!(matches!(host.frames.recv_timeout(Duration::from_millis(800)),Err(mpsc::RecvTimeoutError::Timeout)),
        "a manual result read must suppress the second voice path");
    host.send(json!({"id":10003,"method":"panel.action","params":{"action":"task-status"}}));
    assert_eq!(host.recv(deadline)["id"],10003);
}

#[test]
fn backend_reads_multiline_result_commands_without_a_gateway() {
    let dir = tempfile::tempdir().unwrap();
    recovered_job(dir.path());
    let mut host = Host::start(dir.path());
    host.send(json!({"id":10001,"method":"init","params":{"api":2,"settings":{
        "gateway_url":"wss://localhost","api_token":"mock-token","notification":"off"
    }}}));
    let deadline=Instant::now()+Duration::from_secs(10);
    assert_eq!(host.recv(deadline)["result"]["api"],2);
    for (n,content) in ["openclaw_result\nmain","openclaw_result\tmain",
            "agent:main\nopenclaw_result","agent:main\nopenclaw_result 11111111-1111-4111-8111-111111111111"].iter().enumerate(){
        host.send(json!({"id":10100+n,"method":"llm.chat","params":{"messages":[{"role":"user","content":content}]}}));
        let frame=host.recv(deadline);
        assert_eq!(frame["result"],"private test answer","{frame}");
    }
}

#[test]
fn enabling_announcements_does_not_read_old_private_results() {
    let dir=tempfile::tempdir().unwrap();
    recovered_job(dir.path());
    let mut host=Host::start(dir.path());
    let mut settings=json!({"gateway_url":"wss://localhost","api_token":"mock-token","notification":"off"});
    host.send(json!({"id":10001,"method":"init","params":{"api":2,"info":{"dialog_prompt":true},"settings":settings}}));
    let deadline=Instant::now()+Duration::from_secs(10);
    assert_eq!(host.recv(deadline)["result"]["api"],2);
    settings["notification"]=json!("summary");
    host.send(json!({"id":10002,"method":"configure","params":settings}));
    assert_eq!(host.recv(deadline)["id"],10002);
    assert!(matches!(host.frames.recv_timeout(Duration::from_secs(3)),Err(mpsc::RecvTimeoutError::Timeout)),
        "historical private answers should not even cause a dialogue probe");
    host.send(json!({"id":10003,"method":"tool","params":{"name":"openclaw_result","arguments":{}}}));
    assert_eq!(host.recv(deadline)["result"]["result"],"private test answer");
}

#[test]
fn backend_result_and_default_agent_select_use_framed_api_without_new_task(){
    let dir=tempfile::tempdir().unwrap();recovered_job(dir.path());
    let mut host=Host::start(dir.path());
    host.send(json!({"id":10001,"method":"init","params":{"api":2,"info":{"dialog_prompt":true},"settings":{
        "gateway_url":"wss://localhost","api_token":"mock-token","notification":"off","allowed_agents":"main,codex"
    }}}));
    let deadline=Instant::now()+Duration::from_secs(15);assert_eq!(host.recv(deadline)["result"]["api"],2);
    host.send(json!({"id":10002,"method":"llm.chat","params":{"messages":[{"role":"system","content":"ignored"},{"role":"user","content":"openclaw_result main"}],"tools":[]}}));
    let reply=host.recv(deadline);assert_eq!(reply["id"],10002);assert_eq!(reply["result"],"private test answer");
    // Existing valid choice stays visibly selected, with no second control.
    host.send(json!({"id":10003,"method":"panel.page.render","params":{"changed":"default_agent","values":{"allowed_agents":"main,codex","default_agent":"codex"}}}));
    let reply=host.recv(deadline);assert_eq!(reply["id"],10003);
    let fields=&reply["result"]["fields"];
    assert!(fields.get("agent_picker").is_none());
    assert_eq!(fields["default_agent"]["options"],json!([{"value":"codex","label":"codex"},{"value":"main","label":"main"}]));
    assert!(fields["default_agent"].get("value").is_none());
    assert!(!reply.to_string().contains("mock-token"));
    // Owner's exact scenario: one allowed agent and an obsolete default.
    host.send(json!({"id":10004,"method":"panel.page.render","params":{"changed":"allowed_agents","values":{"allowed_agents":"homeassistant","default_agent":"homeassistant2","backend_agent":"codex"}}}));
    let reply=host.recv(deadline);let fields=&reply["result"]["fields"];
    assert_eq!(fields["default_agent"]["value"],"homeassistant");
    assert_eq!(fields["default_agent"]["options"],json!([{"value":"homeassistant","label":"homeassistant"}]));
    assert_eq!(fields["backend_agent"]["value"],"");
    // Valid choice in the next render remains; it is not cleared after selecting.
    host.send(json!({"id":10005,"method":"panel.page.render","params":{"changed":"default_agent","values":{"allowed_agents":"homeassistant","default_agent":"homeassistant"}}}));
    let reply=host.recv(deadline);assert!(reply["result"]["fields"]["default_agent"].get("value").is_none());
    // Multiple allowed agents require an explicit choice after removal.
    host.send(json!({"id":10006,"method":"panel.page.render","params":{"changed":"allowed_agents","values":{"allowed_agents":"main,codex","default_agent":"homeassistant"}}}));
    assert_eq!(host.recv(deadline)["result"]["fields"]["default_agent"]["value"],"");
    // Invalid list is not silently repaired or authorized.
    host.send(json!({"id":10007,"method":"panel.page.render","params":{"changed":"allowed_agents","values":{"allowed_agents":"main,INVALID!","default_agent":"main"}}}));
    assert!(host.recv(deadline)["result"]["fields"].get("default_agent").is_none());
    // All maintenance actions remain reachable; reset is explicitly confirmed.
    host.send(json!({"id":10008,"method":"panel.action","params":{"action":"maintenance"}}));
    let menu=host.recv(deadline);assert_eq!(menu["result"]["prompt"]["step"],"maintenance-action");assert_eq!(menu["result"]["prompt"]["options"].as_array().unwrap().len(),4);
    host.send(json!({"id":10009,"method":"panel.action","params":{"action":"maintenance","step":"maintenance-action","value":"reset-pairing"}}));
    assert_eq!(host.recv(deadline)["result"]["prompt"]["step"],"confirm-reset");
    host.send(json!({"id":10010,"method":"panel.action","params":{"action":"maintenance","step":"confirm-reset","value":"no"}}));
    assert_eq!(host.recv(deadline)["result"]["message"],"Токен устройства сохранён.");
    host.send(json!({"id":10011,"method":"panel.action","params":{"action":"maintenance","step":"maintenance-action","value":"diagnostics"}}));
    let reply=host.recv(deadline);assert!(reply["result"]["message"].as_str().unwrap().contains("Gateway token: задан"));assert!(!reply.to_string().contains("mock-token"));
    let jobs:Value=serde_json::from_slice(&std::fs::read(dir.path().join("jobs.json")).unwrap()).unwrap();assert_eq!(jobs.as_array().unwrap().len(),1);assert_eq!(jobs[0]["notice_attempted"],true);
}

#[test]
fn accepted_new_dialog_pins_the_announced_job_and_does_not_repeat(){
    check_new_dialog("ready","Ответ агента OpenClaw main готов. Хотите узнать результат?");
}

#[test]
fn summary_new_dialog_reads_the_answer_and_pins_the_result(){
    check_new_dialog("summary","OpenClaw, агент main: private test answer");
}

fn check_new_dialog(notification:&str,opening:&str){
    let dir=tempfile::tempdir().unwrap();recovered_job(dir.path());
    let path=dir.path().join("jobs.json");let mut jobs:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    jobs.as_array_mut().unwrap().push(json!({"id":"22222222-2222-4222-8222-222222222222","origin":"wss://localhost/",
        "agent":"main","session":"agent:main:test","phase":"done","created":2,"deadline":3,"reply":"newer answer from same agent","detail":"ok","notice_attempted":true}));
    jobs.as_array_mut().unwrap().push(json!({"id":"33333333-3333-4333-8333-333333333333","origin":"wss://localhost/",
        "agent":"codex","session":"agent:codex:test","phase":"done","created":3,"deadline":4,"reply":"other agent answer","detail":"ok","notice_attempted":true}));
    std::fs::write(&path,jobs.to_string()).unwrap();
    let mut host=Host::start(dir.path());host.send(json!({"id":10001,"method":"init","params":{"api":2,"info":{"dialog_prompt":true},"settings":{
        "gateway_url":"wss://localhost","api_token":"mock-token","notification":notification,"notification_delivery":"dialog","allowed_agents":"main,codex"
    }}}));
    let deadline=Instant::now()+Duration::from_secs(25);assert_eq!(host.recv(deadline)["result"]["api"],2);
    loop{let frame=host.recv(deadline);match frame["method"].as_str(){
        Some("dialog.active")=>host.send(json!({"id":frame["id"],"result":false})),
        Some("dialog.start")=>{assert_eq!(frame["params"]["text"],opening);host.send(json!({"id":frame["id"],"result":{"ok":true}}));break;},
        other=>panic!("unexpected callback {other:?}"),
    }}
    // Let the accepted callback reach the plugin before the next request.
    std::thread::sleep(Duration::from_millis(100));
    // Reproduce GPT-Live's actual 0.11.9 payload from the owner's logs.
    // Blank strings must not defeat the focus of the newly started dialogue,
    // even when a newer task from the very same agent is in the journal.
    for (n,args) in [json!({"task_id":"","agent":"main"}),json!({"task_id":"  ","agent":" "}),json!({"task_id":null,"agent":null}),json!({})].into_iter().enumerate(){
        host.send(json!({"id":10002+n,"method":"tool","params":{"name":"openclaw_result","arguments":args}}));
        let reply=host.recv(deadline);
        assert_eq!(reply["result"]["agent"],"main");assert_eq!(reply["result"]["result"],"private test answer");
    }
    // An explicit ID is still honored, rather than replaced by the focus.
    host.send(json!({"id":10006,"method":"tool","params":{"name":"openclaw_result","arguments":{"task_id":"22222222-2222-4222-8222-222222222222","agent":"main"}}}));
    assert_eq!(host.recv(deadline)["result"]["result"],"newer answer from same agent");
    host.send(json!({"id":10007,"method":"event","params":{"type":"dialog.ended"}}));assert_eq!(host.recv(deadline)["id"],10007);
    host.send(json!({"id":10008,"method":"tool","params":{"name":"openclaw_result","arguments":{}}}));
    assert_eq!(host.recv(deadline)["result"]["agent"],"codex");
    host.send(json!({"id":10009,"method":"tool","params":{"name":"openclaw_result","arguments":{"task_id":"","agent":"main"}}}));
    assert_eq!(host.recv(deadline)["result"]["result"],"newer answer from same agent");
    assert!(host.frames.recv_timeout(Duration::from_millis(800)).is_err());
    let after:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(after.as_array().unwrap().len(),3,"result retrieval must not create another job");
    assert!(after.as_array().unwrap().iter().all(|j|j["phase"]=="done"&&j["notice_attempted"]==true));
}

#[test]
fn manifest_uses_one_agent_selector_and_native_advanced_sections(){
    let m:Value=serde_json::from_str(include_str!("../plugin.json")).unwrap();
    let fields=m["settings"].as_array().unwrap();
    let top:Vec<&str>=fields.iter().filter(|f|f.get("section").is_none()).map(|f|f["key"].as_str().unwrap()).collect();
    assert_eq!(top,vec!["gateway_url","api_token","allowed_agents","default_agent","notification","notification_delivery"]);
    let selector=fields.iter().find(|f|f["key"]=="default_agent").unwrap();
    assert_eq!(selector["type"],"select");assert!(selector.get("options").is_none());
    assert!(!fields.iter().any(|f|f["key"]=="agent_picker"));
    assert_eq!(m["min_core"],"0.11.9");
    assert_eq!(m["actions"].as_array().unwrap().len(),3);
}
