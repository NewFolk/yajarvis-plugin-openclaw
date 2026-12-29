mod config;
mod gateway;
mod store;
mod voice;

use config::Settings;
use gateway::{Gateway, Identity, Observation, observe, DEVICE_TOKEN_FILE};
use jarvis_plugin_sdk::{Map, Plugin, Response, Value, json, process};
use store::{Job, Journal, Phase, now_ms, cap_text};
use std::{collections::HashSet, fs, path::PathBuf, sync::{Arc, Mutex, MutexGuard}, time::Duration};
use tokio::{sync::Notify, time::{Instant, sleep}};
use uuid::Uuid;
use voice::{Capabilities,Ticket,Tickets,Turns,TurnKey};

const MAX_ACTIVE: usize = 4;
const MAX_JOBS: usize = 32;
const MAX_QUEUED_MS: u64 = 30_000;
const DIALOG_IDLE_GRACE: Duration = Duration::from_secs(2);
const TOOL_NOTICE_GRACE: Duration = Duration::from_secs(4);
const NOTICE_COOLDOWN: Duration = Duration::from_secs(45);
const DIALOG_PROBE_INTERVAL: Duration = Duration::from_secs(2);
const DIALOG_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const DIALOG_PROBE_ERROR_BACKOFF: Duration = Duration::from_secs(5);
// Package scripts verify this marker inside the cross-compiled binary, so that
// an ELF from an older build cannot be accidentally shipped with a new manifest.
const BUILD_ID: &str = concat!("YaJarvisOpenClaw/", env!("CARGO_PKG_VERSION"), "|");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DialogProbe { Active, Idle, Unsupported, Unknown }

impl DialogProbe {
    fn classify(reply: Result<Value, String>) -> Self {
        match reply {
            Ok(Value::Bool(true)) => Self::Active,
            Ok(Value::Bool(false)) => Self::Idle,
            // Exact rejection from YaJarvis 0.11.5's plugin_rpc. This optional
            // capability must not break the existing event-only mode.
            Err(e) if e == "Метод «dialog.active» недоступен плагину" => Self::Unsupported,
            // A timeout, malformed response or other error is NOT proof of idle.
            _ => Self::Unknown,
        }
    }
}

// YaJarvis inherits the Rust plugin's stderr into jarvisd.log; stdout is RPC.
// Call only with fixed messages or sanitized error classifications. Never
// log settings maps, task messages, raw RPC frames, auth data or reply texts.
pub(crate) fn diag(stage:&str,message:&str){
    eprintln!("[openclaw-async] t={} {}: {}",now_ms(),stage,message);
}
fn token_present(settings:&Map<String,Value>)->bool {
    settings.get("api_token").and_then(Value::as_str).is_some_and(|s|!s.trim().is_empty())
}
fn token_status(present:bool)->&'static str {
    if present {"Gateway token: задан (скрыт)"}else{"Gateway token: не задан"}
}


struct State {
    cfg: Result<Settings, String>,
    token_present: bool,
    epoch: u64,
    journal: Journal,
    connected: bool,
    health: String,
    idle_after: Option<Instant>,
    next_notice: Instant,
    dialog_revision: u64,
    dialog_rpc: bool,
    next_dialog_probe: Instant,
    probe_failed: bool,
    refresh: u64,
    refreshed: u64,
    roster: String,
    agents: Vec<String>,
    capabilities: Capabilities,
    tickets: Tickets,
    completing: HashSet<String>,
    turns: Turns,
    ended_seq:u64,
    notice_focus:Option<(String,Instant)>,
    speech_test_running:bool,
    stopping: bool,
}
impl State {
    // Keep voice events and grace periods even when dialog.active is present:
    // the RPC reports only a live session, not all forms of busy/speech.
    fn event(&mut self, kind: &str, now: Instant) {
        match kind {
            "dialog.listening" | "dialog.thinking" | "dialog.speaking_start" => {
                self.dialog_revision = self.dialog_revision.wrapping_add(1);
                if self.idle_after.is_some() { diag("dialog", "Голосовой диалог активен; уведомления отложены"); }
                self.idle_after = None;
            }
            "dialog.ended" => {
                self.dialog_revision = self.dialog_revision.wrapping_add(1);
                self.idle_after = Some(now + DIALOG_IDLE_GRACE);
                self.tickets.clear();
                self.ended_seq=self.ended_seq.wrapping_add(1);
                self.notice_focus=None;
                diag("dialog", "Голосовой диалог завершён; уведомления после паузы");
            }
            _ => {}
        }
    }
    fn hold_notice(&mut self, now: Instant, inline_wait_ms: u64) {
        self.next_notice = self.next_notice.max(now + Duration::from_millis(inline_wait_ms) + TOOL_NOTICE_GRACE);
    }
    fn notice_ready(&self, now: Instant) -> bool {
        self.idle_after.is_some_and(|t| now >= t) && now >= self.next_notice
    }
    fn has_due_notice(&self, now: Instant) -> bool {
        now >= self.next_notice && self.cfg.as_ref().is_ok_and(|cfg|
            cfg.notification != "off" && self.journal.jobs.iter().any(|j|
                j.origin == cfg.origin() && cfg.permits(&j.agent) && j.phase.terminal() && !j.notice_attempted && !self.tickets.contains_key(&j.id)))
    }
    fn may_probe(&self, now: Instant) -> bool {
        self.dialog_rpc && self.has_due_notice(now) && now >= self.next_dialog_probe
            && self.idle_after.is_none_or(|t| now >= t)
    }
    // Do not trust an RPC result taken before a later dialog event or settings
    // change. Never mark a notification as attempted merely by probing.
    fn apply_probe(&mut self, snapshot: (u64, u64), probe: DialogProbe, now: Instant) -> bool {
        if self.stopping || snapshot != (self.epoch, self.dialog_revision) { return false; }
        match probe {
            DialogProbe::Active => {
                if self.idle_after.is_some() { diag("dialog/probe", "Ядро: диалог активен; уведомление отложено"); }
                self.idle_after = None;
                self.probe_failed = false;
                false
            }
            DialogProbe::Idle => {
                self.probe_failed = false;
                self.notice_focus=None;
                if self.idle_after.is_none() {
                    // Recover a missed dialog.ended, but preserve post-dialog grace.
                    self.idle_after = Some(now + DIALOG_IDLE_GRACE);
                    diag("dialog/probe", "Ядро: диалог неактивен; восстановлено ожидание озвучки");
                }
                self.notice_ready(now)
            }
            DialogProbe::Unsupported => {
                self.dialog_rpc = false;
                self.probe_failed = false;
                diag("dialog/probe", "dialog.active недоступен; использую события диалога");
                self.notice_ready(now)
            }
            DialogProbe::Unknown => {
                if !self.probe_failed { diag("dialog/probe", "Не удалось проверить диалог; уведомление сохранено для следующей проверки"); }
                self.probe_failed = true;
                self.next_dialog_probe = now + DIALOG_PROBE_ERROR_BACKOFF;
                false
            }
        }
    }
}
type Shared = Arc<Mutex<State>>;
fn lock(s: &Shared) -> MutexGuard<'_, State> { s.lock().unwrap_or_else(|e| e.into_inner()) }
fn done(j: &mut Job, phase: Phase, detail: String) {
    j.phase = phase; j.detail = detail; j.completed_at = Some(now_ms()); j.message = None;
}
fn status_json(job: &Job) -> Value {
    json!({
        "task_id":job.id,"agent":job.agent,"status":job.phase,
        "message":job.detail,"result":job.reply,
        "queue_ms":job.sent_at.map(|t|t.saturating_sub(job.created)),
        "gateway_ack_ms":job.accepted_at.zip(job.sent_at).map(|(a,b)|a.saturating_sub(b)),
        "reply_truncated":job.reply_truncated,
        "elapsed_ms":job.completed_at.unwrap_or_else(now_ms).saturating_sub(job.created)
    })
}
fn backend_text(v:&Value)->String{
    let agent=v["agent"].as_str().unwrap_or("OpenClaw");
    match v["status"].as_str(){
        Some("done")=>v["result"].as_str().filter(|s|!s.trim().is_empty()).map(|s|cap_text(s,8000))
            .unwrap_or_else(||format!("Задача агента {agent} завершилась, но текст ответа не получен.")),
        Some("failed"|"cancelled"|"unobserved")=>format!("Агент {agent}: {}",v["message"].as_str().unwrap_or("Нет подтверждённого результата")),
        _=>format!("Задача агента {agent} ещё выполняется или ожидает подтверждения. Не запускайте её повторно. Можно запросить результат отдельно."),
    }
}
struct Bridge { state: Shared, wake: Arc<Notify>, identity: Identity, root: PathBuf, host: process::HostLink }
impl Bridge {
    fn new(settings: Map<String, Value>, info:Value, host: process::HostLink, root: PathBuf) -> Result<Self,String> {
        let identity = Identity::load(&root.join("device-key.bin"))?;
        let journal = Journal::open(root.join("jobs.json"))?;
        let supplied=token_present(&settings);
        let cfg = Settings::parse(&settings);
        let health = cfg.as_ref().err().cloned().unwrap_or_else(||"Подключение устанавливается".into());
        diag("init", &format!("{} {}; {}",BUILD_ID,token_status(supplied),health));
        let state = Arc::new(Mutex::new(State {
            cfg, token_present:supplied, epoch:0,journal,connected:false,health,idle_after:Some(Instant::now()+DIALOG_IDLE_GRACE),
            next_notice:Instant::now(),dialog_revision:0,dialog_rpc:true,next_dialog_probe:Instant::now(),probe_failed:false,
            refresh:1,refreshed:0,roster:String::new(),agents:Vec::new(),capabilities:Capabilities::from_info(&info),
            tickets:Tickets::new(),completing:HashSet::new(),turns:Turns::default(),ended_seq:0,notice_focus:None,speech_test_running:false,stopping:false,
        }));
        let wake = Arc::new(Notify::new());
        tokio::spawn(supervise(state.clone(),wake.clone(),identity.clone(),root.clone()));
        tokio::spawn(notify_results(state.clone(),host.clone()));
        tokio::spawn(complete_results(state.clone(),host.clone()));
        Ok(Self { state,wake,identity,root,host })
    }
    fn enqueue(&self,args:&Value,turn:Option<i64>,wait:u64)->Result<(Value,bool),String>{
        let result=enqueue_job(&self.state,&self.identity.id,args,turn,wait)?;
        if !result.1{self.wake.notify_one();}
        Ok(result)
    }

    async fn submit_tool(&self,params:&Value)->Result<Value,String>{
        let now=Instant::now();
        let (ticket,ended,wait)={let st=lock(&self.state);
            let cfg=st.cfg.as_ref().map_err(Clone::clone)?;
            (if cfg.deferred{Ticket::parse(params,now,st.epoch)}else{None},st.ended_seq,cfg.inline_wait_ms)
        };
        let (queued,duplicate)=self.enqueue(&params["arguments"],params["user_turn_id"].as_i64(),wait)?;
        if duplicate{return Ok(queued);}
        await_job(&self.state,queued,wait,ticket,ended).await
    }
    async fn backend_chat(&self,params:&Value)->Result<Value,String>{
        // #448 passes one current user task, no history or local tools. Never
        // forward the system prompt, schemas or entire YaJarvis history.
        let messages=params["messages"].as_array().ok_or("Нет messages")?;
        let message=messages.last().filter(|m|m["role"]=="user").and_then(|m|m["content"].as_str())
            .map(str::trim).filter(|s|!s.is_empty()&&s.len()<=16_000).ok_or("Нет корректной реплики пользователя")?;
        // Explicit read-only delegation protocol for the profile prompt. It
        // is not an OpenClaw instruction and cannot submit a second job.
        if message=="openclaw_result" || message.starts_with("openclaw_result "){
            let selector=message.strip_prefix("openclaw_result").unwrap_or("").trim();
            let args=if selector.is_empty(){json!({})}else if Uuid::parse_str(selector).is_ok(){json!({"task_id":selector})}
                else if config::name_ok(selector){json!({"agent":selector})}else{return Err("Некорректный запрос результата".into());};
            return retrieve_result(&self.state,&args).map(|v|Value::String(backend_text(&v)));
        }
        let (agent,wait,ended)={let st=lock(&self.state);let cfg=st.cfg.as_ref().map_err(Clone::clone)?;
            (cfg.backend_agent.clone(),cfg.backend_wait_ms,st.ended_seq)};
        let (agent,message)=if let Some(rest)=message.strip_prefix("agent:"){
            let (id,task)=rest.split_once('\n').ok_or("Укажите agent:<id> и текст задачи на следующей строке")?;
            if !config::name_ok(id.trim())||task.trim().is_empty(){return Err("Некорректный выбор агента бэкенда".into());}
            (id.trim().to_owned(),task.trim())
        }else{(agent,message)};
        let (queued,_)=self.enqueue(&json!({"agent":agent,"message":message}),None,wait)?;
        // llm.chat is synchronous (30 s at the core), not a tool continuation.
        // Slow jobs live on in our existing journal and notification queue.
        let value=await_job(&self.state,queued,wait,None,ended).await?;
        Ok(Value::String(backend_text(&value)))
    }
    fn event(&self,p:&Value) {
        let mut st=lock(&self.state);
        if let Some(kind)=p["type"].as_str(){
            // A new wake word/button/readback belongs to another conversation,
            // not our opening. Normal listening phases retain the focused job.
            if kind=="dialog.listening"&&p["source"].as_str().is_some_and(|source|
                !matches!(source,"plugin"|"plugin:openclaw-async"|"ready"|"interrupt"|"after_reply"|"resume")){
                st.notice_focus=None;
            }
            st.event(kind,Instant::now());
        }
    }
    fn page(&self,p:&Value)->Value{
        let st=lock(&self.state);
        let saved=st.cfg.as_ref().ok();
        let values=&p["values"];
        let allowed=match values["allowed_agents"].as_str(){
            Some(raw)=>config::parse_allowed(raw),
            None=>Ok(saved.map(|c|c.allowed.clone()).unwrap_or_default()),
        };
        let hint=if st.agents.is_empty(){"ID через запятую. Проверьте подключение, чтобы увидеть список Gateway.".into()}
            else{format!("Доступны в Gateway: {}. Укажите только нужных агентов.",st.agents.join(", "))};
        let Ok(allowed)=allowed else{
            // Do not repair or silently expand an invalid allowlist.
            return json!({"fields":{"allowed_agents":{"hint":"Укажите 1–64 корректных ID через запятую."}}});
        };
        let choices:Vec<Value>=allowed.iter().map(|a|{
            let label=if !st.agents.is_empty()&&!st.agents.contains(a){format!("{a} (не найден в Gateway)")}else{a.clone()};
            json!({"value":a,"label":label})
        }).collect();
        let current=values["default_agent"].as_str().or_else(||saved.map(|c|c.default_agent.as_str())).unwrap_or("main");
        let mut defaults=choices.clone();
        let mut backend=vec![json!({"value":"","label":"Использовать агента по умолчанию"})];backend.extend(choices);
        let mut selected=None;
        if !allowed.iter().any(|a|a==current){
            if allowed.len()==1{selected=allowed.first().cloned();}
            else if allowed.len()>1{
                defaults.insert(0,json!({"value":"","label":"Выберите агента"}));
                selected=Some(String::new());
            }
        }
        let mut fields=json!({"default_agent":{"options":defaults},"backend_agent":{"options":backend},
            "allowed_agents":{"hint":cap_text(&hint,400)}});
        // If the user changes the allowlist, keep a still-permitted default;
        // choose automatically only when exactly one permitted agent exists.
        // Changing the draft never saves it or authorizes another agent.
        if let Some(selected)=selected.filter(|a|a!=current){ fields["default_agent"]["value"]=json!(selected); }
        if values["backend_agent"].as_str().is_some_and(|a|!a.is_empty()&&!allowed.iter().any(|id|id==a)){
            fields["backend_agent"]["value"]=json!("");
        }
        json!({"fields":fields})
    }
    async fn panel(&self,p:&Value) -> Result<Value,String> {
        let action=if p["action"]=="maintenance"{
            match p["step"].as_str().unwrap_or(""){
                ""=>return Ok(json!({"prompt":{"step":"maintenance-action","type":"select","label":"Дополнительные действия","options":[
                    {"value":"diagnostics","label":"Диагностика подключения"},
                    {"value":"test-speech","label":"Проверить звуковое уведомление"},
                    {"value":"ack-unknown","label":"Снять блокировки неизвестных задач"},
                    {"value":"reset-pairing","label":"Сбросить токен устройства"}
                ]}})),
                "maintenance-action"=>p["value"].as_str().filter(|v|matches!(*v,"diagnostics"|"test-speech"|"ack-unknown"|"reset-pairing")),
                "confirm-unknown"=>Some("ack-unknown"),
                "confirm-reset"=>Some("reset-pairing"),
                _=>None,
            }
        }else{p["action"].as_str()};
        match action {
            Some("test-connection") => {
                let seq={
                    let mut st=lock(&self.state);
                    diag("panel","Проверка подключения запрошена");
                    if let Err(e)=&st.cfg {
                        diag("config",e);
                        return Ok(json!({"message":format!("{}. {}",e,token_status(st.token_present))}));
                    }
                    st.refresh=st.refresh.saturating_add(1); st.refresh
                };
                self.wake.notify_one();
                let end=Instant::now()+Duration::from_secs(12);
                loop {
                    {
                        let st=lock(&self.state);
                        if st.refreshed>=seq || Instant::now()>=end {
                            return Ok(json!({"message":cap_text(&format!("{}. {}. {}",token_status(st.token_present),st.health,st.roster),480)}));
                        }
                    }
                    sleep(Duration::from_millis(200)).await;
                }
            }
            Some("diagnostics")=>{
                let st=lock(&self.state);
                let config_status=match &st.cfg {
                    Ok(cfg)=>format!("Настройки OK; {} порт {}; сессии {}; уведомления {}",cfg.url.scheme(),cfg.url.port_or_known_default().unwrap_or(0),if cfg.persistent{"persistent"}else{"stateless"},cfg.notification),
                    Err(e)=>format!("Ошибка настроек: {e}"),
                };
                let voice_status=if st.idle_after.is_none() {"жду завершения диалога"} else if st.notice_ready(Instant::now()) {"готова"} else {"пауза"};
                let pending=st.cfg.as_ref().map(|cfg|st.journal.jobs.iter().filter(|j|j.origin==cfg.origin()&&cfg.permits(&j.agent)&&j.phase.terminal()&&!j.notice_attempted).count()).unwrap_or_default();
                let dialog_mode=if !st.dialog_rpc {"события"} else if st.probe_failed {"dialog.active: не подтверждён"} else {"dialog.active + события"};
                Ok(json!({"message":cap_text(&format!("{}. {}. {}. Озвучка: {voice_status}; ожидает {pending}; {dialog_mode}; билетов: {}. Логи: фильтр openclaw-async.",token_status(st.token_present),config_status,st.health,st.tickets.len()),480)}))
            }
            Some("test-speech")=>{
                diag("notify/test","Запрошена тестовая озвучка");
                let (announce,cfg)={let st=lock(&self.state);(st.capabilities.announce,st.cfg.clone().ok())};
                let text="Проверка голосового уведомления OpenClaw. Джарвис на связи.";
                if announce&&cfg.as_ref().is_none_or(|c|c.delivery!="say"){
                    let mut params=json!({"text":text,"respect_night":true});
                    if let Some((from,to))=cfg.and_then(|c|c.quiet_hours){params["quiet_hours"]=json!({"from":from,"to":to});}
                    let host=self.host.clone();let state=self.state.clone();
                    {let mut st=lock(&state);if st.speech_test_running{return Ok(json!({"message":"Проверка уже выполняется."}));}st.speech_test_running=true;}
                    tokio::spawn(async move{
                        match host.call("dialog.announce",params,Duration::from_secs(45)).await{
                            Ok(Value::Bool(true))=>diag("notify/test","YaJarvis подтвердил окончание тестовой озвучки"),
                            Ok(Value::Bool(false))=>diag("notify/test","Тестовая озвучка пропущена ядром"),
                            _=>diag("notify/test","Тестовая озвучка не подтверждена"),
                        }
                        lock(&state).speech_test_running=false;
                    });
                    Ok(json!({"message":"Тест запущен. Дождитесь фразы; итог dialog.announce будет в журнале openclaw-async."}))
                }else{match say_request(&self.host,text).await {
                    true=>Ok(json!({"message":"Запрос озвучки принят ядром. Проверьте, прозвучала ли фраза. Если колонка занята, YaJarvis может её пропустить."})),
                    false=>Ok(json!({"message":"Ядро не подтвердило запрос озвучки. Проверьте лог openclaw-async."})),
                }}
            }
            Some("task-status")=>{
                let st=lock(&self.state);
                let mut lines=vec![st.health.clone()];
                if let Ok(cfg)=&st.cfg {
                    for j in st.journal.jobs.iter().rev().filter(|j|j.origin==cfg.origin() && cfg.permits(&j.agent)).take(5) {
                        lines.push(format!("{} / {}: {}",j.agent,cap_text(&j.id,8),j.detail));
                    }
                }
                Ok(json!({"message":cap_text(&lines.join("\n"),480)}))
            }
            Some("ack-unknown")=>{
                let mut st=lock(&self.state);
                let cfg=st.cfg.as_ref().map_err(Clone::clone)?.clone();
                if p["step"]!="confirm-unknown" {
                    return Ok(json!({"prompt":{"step":"confirm-unknown","type":"select","label":"Вы проверили ВСЕ неизвестные задачи в Gateway?","options":[{"value":"no","label":"Нет — оставить блокировки"},{"value":"yes","label":"Да — разрешить новые задачи"}]}}));
                }
                if p["value"]!="yes"{return Ok(json!({"message":"Блокировки сохранены."}));}
                st.journal.change(|jobs|for j in jobs.iter_mut().filter(|j|j.phase==Phase::Unobserved&&j.origin==cfg.origin()&&cfg.permits(&j.agent)){j.unknown_acknowledged=true;})?;
                Ok(json!({"message":"Блокировки сняты вручную. Исход старых задач остаётся неизвестным; они не будут повторены."}))
            }
            Some("reset-pairing")=>{
                if p["step"]!="confirm-reset"{
                    return Ok(json!({"prompt":{"step":"confirm-reset","type":"select","label":"Сбросить токен устройства? Может потребоваться новое подтверждение pairing.","options":[{"value":"no","label":"Нет — сохранить подключение"},{"value":"yes","label":"Да — сбросить локальный токен"}]}}));
                }
                if p["value"]!="yes"{return Ok(json!({"message":"Токен устройства сохранён."}));}
                let mut st=lock(&self.state);
                if st.journal.jobs.iter().any(|j|j.phase.active()) {
                    return Err("Сначала дождитесь завершения активных задач или окончания наблюдения".into());
                }
                match fs::remove_file(self.root.join(DEVICE_TOKEN_FILE)){
                    Ok(())=>(),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                    Err(_)=>return Err("Не удалось удалить токен устройства".into()),
                }
                st.epoch+=1;st.connected=false;st.tickets.clear();st.completing.clear();st.notice_focus=None;st.health="Переподключение с настроенным Gateway token".into();
                self.wake.notify_one();
                Ok(json!({"message":"Локальный device token сброшен; ключ устройства и сессии сохранены. Повторите проверку подключения."}))
            }
            _=>Err("Неизвестное действие".into())
        }
    }
}
impl Plugin for Bridge {
    fn tools(&self)->Vec<Value>{
        vec![
            json!({"type":"function","name":"ask_openclaw",
                "description":"Поставить НОВУЮ явно адресованную OpenClaw задачу в очередь выбранного агента. Ответ может быть готов сразу, отложен в исходный диалог или возвращён как статус с task_id. Для чтения результата, в том числе после уведомления о готовности, используй только openclaw_result. Ошибка чтения не означает, что задачу нужно отправить снова. Обычный разговор не передавать.",
                "parameters":{"type":"object","properties":{"message":{"type":"string","description":"Текст задачи без транскрипта всего разговора"},"agent":{"type":"string","description":"Точный ID разрешённого агента; при продолжении укажи того же агента"}},"required":["message"]}}),
            json!({"type":"function","name":"openclaw_result",
                "description":"Прочитать сохранённое состояние или ответ уже поставленной задачи, без нового запуска. Если пользователь ответил «да» на вопрос о готовности или просит продолжить после начала ответа, вызови этот инструмент: без task_id он читает объявленную задачу в новом диалоге, иначе последнюю подходящую. Если чтение не удалось, уточни задачу, не вызывай ask_openclaw повторно.",
                "parameters":{"type":"object","properties":{"task_id":{"type":"string","description":"Необязательный точный ID ранее полученной задачи; пропусти, если неизвестен"},"agent":{"type":"string","description":"Необязательный точный ID агента; пропусти, если неизвестен"}}}})
        ]
    }
    fn configure(&self,settings:Map<String,Value>){
        let cfg=Settings::parse(&settings);
        let supplied=token_present(&settings);
        let mut st=lock(&self.state);
        if st.cfg==cfg && st.token_present==supplied{return;}
        st.token_present=supplied;
        diag("config",&format!("{}; {}",token_status(supplied),cfg.as_ref().err().map(String::as_str).unwrap_or("Настройки OK")));
        st.cfg=cfg;st.epoch+=1;st.connected=false;st.roster.clear();st.agents.clear();st.refresh=st.refresh.saturating_add(1);st.tickets.clear();st.completing.clear();st.notice_focus=None;
        st.health=st.cfg.as_ref().err().cloned().unwrap_or_else(||"Настройки изменены; подключение".into());
        // Queued commands must not silently migrate to a new configuration.
        if st.journal.jobs.iter().any(|j|j.phase==Phase::Queued){
            if st.journal.change(|jobs|for j in jobs.iter_mut().filter(|j|j.phase==Phase::Queued){
                done(j,Phase::Cancelled,"Настройки изменились до отправки".into());j.notice_attempted=true;
            }).is_err(){st.health="Ошибка журнала; отправки заблокированы".into();st.cfg=Err(st.health.clone());}
        }
        self.wake.notify_one();
    }
    fn stop(&self){let mut st=lock(&self.state);st.stopping=true;self.wake.notify_one();}
    fn request(&self,method:&str,params:Value)->Response<'_>{
        let method=method.to_owned();
        Box::pin(async move {
            match method.as_str(){
                "tool" if params["name"]=="ask_openclaw"=>self.submit_tool(&params).await,
                "llm.chat"=>self.backend_chat(&params).await,
                "panel.page.render"=>Ok(self.page(&params)),
                "tool" if params["name"]=="openclaw_result"=>retrieve_result(&self.state,&params["arguments"]),
                "tool"=>Err("Неизвестный инструмент".into()),
                "event"=>{self.event(&params);Ok(Value::Null)},
                "panel.action"=>self.panel(&params).await,
                _=>Ok(Value::Null),
            }
        })
    }
}

async fn await_job(state:&Shared,queued:Value,wait:u64,ticket:Option<Ticket>,ended:u64)->Result<Value,String>{
        let id=queued["task_id"].as_str().ok_or("Нет task_id")?.to_owned();
        let end=Instant::now()+Duration::from_millis(wait);
        loop {
            let terminal={
                let mut st=lock(state);
                let cfg=st.cfg.as_ref().map_err(Clone::clone)?;
                let Some(job)=st.journal.jobs.iter().find(|j|j.id==id&&j.origin==cfg.origin()&&cfg.permits(&j.agent)) else {
                    return Err("Задача больше недоступна с текущими настройками; не повторять запрос".into());
                };
                if job.phase.terminal(){true}
                else if Instant::now()>=end {
                    let status=status_json(job);
                    if let Some(ticket)=ticket.filter(|t|!t.expired(Instant::now(),st.epoch)&&st.ended_seq==ended&&cfg.deferred&&!st.stopping){
                        st.tickets.insert(id,ticket);
                        diag("deferred","Принят билет исходного диалога; ожидаю результат задачи");
                        return Ok(json!({"deferred":true,"message":"Запрос принят. Ожидаю результат OpenClaw."}));
                    }
                    return Ok(status);
                }else{false}
            };
            if terminal{return retrieve_result(state,&json!({"task_id":id}));}
            sleep(Duration::from_millis(100)).await;
        }
    }

// Live providers may serialize omitted optional strings as "" rather than
// omitting them. Treat blank strings as absent, but never ignore bad types.
fn optional_selector<'a>(args:&'a Value,key:&str)->Result<Option<&'a str>,String>{
    match args.get(key){
        None|Some(Value::Null)=>Ok(None),
        Some(Value::String(s))=>Ok(Some(s.trim()).filter(|s|!s.is_empty())),
        _=>Err(format!("Некорректный {key}")),
    }
}

fn retrieve_result(state:&Shared,args:&Value)->Result<Value,String>{
        let mut st=lock(state);
        let cfg=st.cfg.as_ref().map_err(Clone::clone)?.clone();
        let agent=optional_selector(args,"agent")?;
        let id=optional_selector(args,"task_id")?;
        if agent.is_some_and(|a|!cfg.permits(a)) {return Err("Агент не разрешён".into());}
        let eligible=|j:&&Job|j.origin==cfg.origin()&&cfg.permits(&j.agent)&&agent.is_none_or(|a|j.agent==a);
        let focused=st.notice_focus.as_ref().filter(|(_,t)|Instant::now()<*t).map(|(id,_)|id.as_str());
        let job=if let Some(id)=id{st.journal.jobs.iter().filter(eligible).find(|j|j.id==id)}else{
            focused.and_then(|id|st.journal.jobs.iter().filter(eligible).find(|j|j.id==id))
                .or_else(||st.journal.jobs.iter().rev().find(eligible))
        }.cloned()
            .ok_or("Нет подходящей задачи в журнале. Уточни агента или ID задачи; не запускай её повторно.")?;
        // If the user already fetched the final result, don't announce it later.
        if job.phase.terminal() && !job.notice_attempted {
            st.journal.change(|jobs|if let Some(j)=Journal::find_mut(jobs,&job.id){j.notice_attempted=true;})?;
        }
        if job.phase.terminal(){st.tickets.remove(&job.id);st.completing.remove(&job.id);}
        diag("result","Сохранённое состояние задачи прочитано; новая задача не отправлена");
        st.hold_notice(Instant::now(),0);
        Ok(status_json(&job))
    }

fn enqueue_job(state:&Shared, device_id:&str, args:&Value, turn:Option<i64>,wait:u64)->Result<(Value,bool),String>{
        let mut st = lock(state);
        let cfg = st.cfg.as_ref().map_err(Clone::clone)?.clone();
        let message = args["message"].as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 16_000)
            .ok_or("Укажите непустое сообщение до 16000 байт")?;
        let agent = optional_selector(args,"agent")?.unwrap_or(&cfg.default_agent).to_owned();
        if !cfg.permits(&agent) {
            // Do not echo model-supplied values (which may contain secrets).
            diag("agent", "Отклонён локально: ID не разрешён; задача не отправлена");
            return Err(format!("Агент не разрешён. Задача не отправлена. Допустимые ID: {}",cap_text(&cfg.allowed.join(", "),175)));
        }
        let key=TurnKey::new(turn,&agent,message);
        if let Some(id)=key.as_ref().and_then(|k|st.turns.get(k)){
            diag("agent/dedup","Повтор вызова для той же реплики; новая задача не отправлена");
            let job=st.journal.jobs.iter().find(|j|j.id==id&&j.origin==cfg.origin()&&j.agent==agent)
                .ok_or("Этот запрос уже принят; повторной отправки не будет")?;
            let mut result=status_json(job);
            // Do not create another deferred ticket or duplicate an already pending delivery.
            result["result"]=Value::Null;
            result["message"]=json!("Повтор вызова для той же реплики. Новая задача не отправлена; проверь openclaw_result.");
            return Ok((result,true));
        }
        if !st.connected { return Err(format!("OpenClaw не подключён: {}. Задача не отправлена.",st.health)); }
        let active = st.journal.jobs.iter().filter(|j|j.phase.active()).count();
        if active >= MAX_ACTIVE { return Err("Очередь заполнена; проверьте результаты существующих задач".into()); }
        // Do not admit concurrent work in the same persistent session.
        if st.journal.jobs.iter().any(|j| j.phase == Phase::Unobserved && !j.unknown_acknowledged && j.origin == cfg.origin() && j.agent == agent) {
            return Err("Исход предыдущей задачи неизвестен. Проверьте её в OpenClaw и подтвердите снятие блокировки в панели".into());
        }
        if cfg.persistent && st.journal.jobs.iter().any(|j| j.phase.active() && j.origin == cfg.origin() && j.agent == agent) {
            return Err("У этого агента есть незавершённая задача. Проверьте её через openclaw_result".into());
        }
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let job = Job { id:id.clone(),origin:cfg.origin(),agent:agent.clone(),session:cfg.session(&agent,device_id,&id),
            phase:Phase::Queued,created:now,deadline:now.saturating_add(cfg.observe_minutes*60_000),
            sent_at:None,accepted_at:None,completed_at:None,reply:None,reply_truncated:false,detail:"Принято в локальную очередь; Gateway ещё не подтвердил приём".into(),
            notice_attempted:false,unknown_acknowledged:false,message:Some(message.to_owned()) };
        let removable=|j:&Job|j.phase.terminal() && (j.phase!=Phase::Unobserved || j.unknown_acknowledged);
        if st.journal.jobs.len()>=MAX_JOBS && !st.journal.jobs.iter().any(removable) {
            return Err("Журнал заполнен неопределёнными задачами; требуется проверка в Gateway".into());
        }
        st.journal.change(|jobs| {
            if jobs.len()>=MAX_JOBS {
                if let Some(i)=jobs.iter().position(removable){jobs.remove(i);}
            }
            jobs.push(job);
        })?;
        if let Some(key)=key{st.turns.insert(key,id.clone());}
        // Do not infer Live from a tool call: text panel calls are identical.
        // Leave the actual dialog event gate intact and hold any notice until
        // after the inline observation and the model's immediate reply.
        st.hold_notice(Instant::now(),wait);
        Ok((json!({"task_id":id,"agent":agent,"status":"queued",
            "message":"Задача поставлена в локальную очередь. Не повторяй запрос. После завершения можно вызвать openclaw_result; при разрешённых уведомлениях Джарвис сообщит о готовности."}),false))
    }


fn update_job(s:&Shared,id:&str,f:impl FnOnce(&mut Job))->Result<(),String>{
    let mut st=lock(s);
    st.journal.change(|jobs|if let Some(j)=Journal::find_mut(jobs,id){f(j)})?;
    Ok(())
}
fn disconnected(s:&Shared,epoch:u64,msg:String){
    let mut st=lock(s);
    if st.epoch==epoch {
        if st.connected || st.health!=msg{diag("connection/error",&msg);}
        st.connected=false;st.health=msg;st.refreshed=st.refresh;
    }
}
fn candidates(s:&Shared,cfg:&Settings)->(Vec<Job>,Vec<Job>){
    let st=lock(s);
    let queued=st.journal.jobs.iter().filter(|j|j.origin==cfg.origin() && j.phase==Phase::Queued && cfg.permits(&j.agent)).cloned().collect();
    let running=st.journal.jobs.iter().filter(|j|j.origin==cfg.origin() && matches!(j.phase,Phase::Uncertain|Phase::Running) && cfg.permits(&j.agent)).cloned().collect();
    (queued,running)
}
fn expire(s:&Shared)->Result<(),String>{
    let mut st=lock(s);let now=now_ms();
    if !st.journal.jobs.iter().any(|j|j.phase.active() && (now>=j.deadline || (j.phase==Phase::Queued && now.saturating_sub(j.created)>MAX_QUEUED_MS))){return Ok(());}
    st.journal.change(|jobs|for j in jobs.iter_mut().filter(|j|j.phase.active()){
        if j.phase==Phase::Queued && (now>=j.deadline || now.saturating_sub(j.created)>MAX_QUEUED_MS){
            done(j,Phase::Cancelled,"Время нахождения в очереди истекло; запрос не отправлен".into());
        } else if now>=j.deadline {
            done(j,Phase::Unobserved,"Истёк локальный срок наблюдения. Итог выполнения неизвестен; не повторять автоматически".into());
        }
    })
}
async fn submit(gw:&mut Gateway,s:&Shared,epoch:u64,j:Job)->Result<(),String>{
    let msg=j.message.as_ref().ok_or("В очереди отсутствует сообщение")?;
    // This transition must be durable *before* WS send. An uncertain run is never resubmitted.
    {
        let mut st=lock(s);
        if st.epoch!=epoch || !st.connected || st.stopping {return Ok(());}
        if !st.journal.jobs.iter().any(|x|x.id==j.id && x.phase==Phase::Queued){return Ok(());}
        if now_ms().saturating_sub(j.created)>MAX_QUEUED_MS {return Ok(());}
        st.journal.change(|jobs|if let Some(x)=Journal::find_mut(jobs,&j.id){
            x.phase=Phase::Uncertain;x.sent_at=Some(now_ms());x.message=None;x.detail="Запрос отправляется; подтверждение ещё не получено".into();
        })?;
    }
    diag("agent","Отправка задачи (одна попытка)");
    let payload=gw.rpc("agent",json!({"message":msg,"agentId":j.agent,"sessionKey":j.session,
        "idempotencyKey":j.id,"deliver":false}),Duration::from_secs(6)).await;
    match payload {
        Ok(v) if v["runId"].as_str()==Some(j.id.as_str()) && matches!(v["status"].as_str(),Some("accepted"|"in_flight"))=>{
            update_job(s,&j.id,|x|{x.phase=Phase::Running;x.accepted_at=Some(now_ms());x.detail="Gateway подтвердил приём; задача выполняется".into();})?;
            diag("agent","Приём подтверждён Gateway");
            Ok(())
        }
        Ok(_) => {
            diag("agent","Нет однозначного подтверждения; повторной отправки не будет");
            update_job(s,&j.id,|x|x.detail="Нет однозначного подтверждения приёма; проверяю только runId".into())?;
            Ok(())
        }
        Err(e)=>{
            diag("agent/error",&e.public());
            update_job(s,&j.id,|x|x.detail=format!("{}; исход неизвестен, проверяю только runId",e.public()))?;
            if e.disconnected(){Err(e.public())}else{Ok(())}
        }
    }
}
async fn poll(gw:&mut Gateway,s:&Shared,cfg:&Settings,j:&Job)->Result<(),String>{
    let v=match gw.rpc("agent.wait",json!({"runId":j.id,"timeoutMs":750}),Duration::from_secs(4)).await{
        Ok(v)=>v,
        Err(e) if e.disconnected()=>return Err(e.public()),
        Err(_)=>return Ok(()), // e.g. missing run; no new execution and no guessed result.
    };
    match observe(&j.id,&v).map_err(|e|e.public())?{
        Observation::Pending=>(),
        Observation::Done(reply,detail)=>{
            diag("agent.wait",if reply.is_some(){"Получен конечный статус и текст результата"}else{"Получен конечный статус; текста результата нет"});
            let truncated=reply.as_ref().is_some_and(|s|s.chars().count()>8000);
            let reply=reply.map(|s|gw.clean_reply(cfg,&s));
            update_job(s,&j.id,|x|{done(x,Phase::Done,detail);x.reply=reply;x.reply_truncated=truncated;})?;
        }
        Observation::Failed(detail)=>{
            diag("agent.wait/error","Gateway подтвердил ошибку выполнения");
            update_job(s,&j.id,|x|done(x,Phase::Failed,detail))?;
        }
    }
    Ok(())
}
async fn supervise(s:Shared,wake:Arc<Notify>,identity:Identity,root:PathBuf){
    let mut backoff=1;
    let token_path=root.join(DEVICE_TOKEN_FILE);
    loop {
        if let Err(e)=expire(&s){let mut st=lock(&s);st.connected=false;st.health=e;}
        let (cfg,epoch,stopping)= {let st=lock(&s);(st.cfg.clone(),st.epoch,st.stopping)};
        if stopping{return;}
        let cfg=match cfg{
            Ok(c)=>c,
            Err(_)=>{tokio::select!{_=wake.notified()=>(),_=sleep(Duration::from_secs(2))=>()};continue;}
        };
        let mut gw=match Gateway::connect(&cfg,&identity,&token_path).await{
            Ok(gw)=>gw,
            Err(e)=>{
                disconnected(&s,epoch,e);
                tokio::select!{_=wake.notified()=>(),_=sleep(Duration::from_secs(backoff))=>()};
                backoff=(backoff*2).min(30);continue;
            }
        };
        {
            let mut st=lock(&s);
            if st.epoch!=epoch||st.stopping{continue;}
            if let Err(e)=gw.persist_device_token(&cfg,&identity,&token_path){
                st.health=e;
                st.connected=false;
                st.refreshed=st.refresh;
                // Don't retain a connection whose required credential could not be persisted.
                st.cfg=Err(st.health.clone());
                continue;
            }
            st.connected=true;st.health=format!("Gateway подключён, версия {}, protocol 4",gw.version);
            diag("connection","Gateway подключён и авторизован");
        }
        backoff=1;
        let mut next_poll=Instant::now();
        let mut rotation=0usize;
        loop {
            let (changed,refresh,refreshed)={let st=lock(&s);(st.stopping||st.epoch!=epoch,st.refresh,st.refreshed)};
            if changed {break;}
            if let Err(e)=expire(&s){disconnected(&s,epoch,e);break;}
            let (queued,running)=candidates(&s,&cfg);
            if let Some(j)=queued.into_iter().next(){
                if let Err(e)=submit(&mut gw,&s,epoch,j).await{disconnected(&s,epoch,e);break;}
                continue;
            }
            if refresh>refreshed {
                let (roster,agents)=if gw.can_list {
                    match gw.rpc("agents.list",json!({}),Duration::from_secs(3)).await{
                        Ok(v)=>{
                            let agents=v["agents"].as_array().into_iter().flatten().filter_map(|a|a["id"].as_str())
                                .filter(|a|config::name_ok(a)).map(str::to_owned).take(500).collect::<Vec<_>>();
                            (if agents.is_empty(){"Gateway не вернул список агентов".into()}else{format!("Агенты: {}",agents.join(", "))},agents)
                        }
                        Err(e) if e.disconnected()=>{disconnected(&s,epoch,e.public());break;}
                        Err(_)=>("agents.list не разрешён; используйте ручной список".into(),Vec::new()),
                    }
                }else{("agents.list не объявлен; используйте ручной список".into(),Vec::new())};
                diag("agents.list",if roster.starts_with("Агенты:"){"Список агентов получен"}else{"Список агентов не получен"});
                let mut st=lock(&s);if st.epoch==epoch{st.roster=roster;st.agents=agents;st.refreshed=refresh;}
            }
            if !running.is_empty()&&Instant::now()>=next_poll{
                let j=&running[rotation%running.len()];rotation=rotation.wrapping_add(1);
                if let Err(e)=poll(&mut gw,&s,&cfg,j).await{disconnected(&s,epoch,e);break;}
                next_poll=Instant::now()+Duration::from_secs(1);
            }
            // Drive ping/close and drain unsolicited events, even when there are no jobs.
            // One socket, no additional HTTP calls or periodic resubmissions.
            if let Err(e)=gw.idle(Duration::from_millis(200)).await{disconnected(&s,epoch,e.public());break;}
        }
        tokio::select!{_=wake.notified()=>(),_=sleep(Duration::from_secs(backoff))=>()};
        backoff=(backoff*2).min(30);
    }
}
// Claim each output durably before calling the host. A restart or ambiguous
// delivery never creates a second output or repeats an OpenClaw command.
fn claim_completion(st:&mut State,now:Instant)->Result<Option<(Ticket,Job)>,String>{
    let epoch=st.epoch;
    st.tickets.retain(|id,t|!t.expired(now,epoch)&&st.journal.jobs.iter().any(|j|j.id==*id&&!j.notice_attempted));
    let Ok(cfg)=&st.cfg else{return Ok(None)};
    let job=st.journal.jobs.iter().find(|j|j.origin==cfg.origin()&&cfg.permits(&j.agent)&&j.phase.terminal()&&!j.notice_attempted&&st.tickets.contains_key(&j.id)).cloned();
    let Some(job)=job else{return Ok(None)};
    st.journal.change(|jobs|if let Some(j)=Journal::find_mut(jobs,&job.id){j.notice_attempted=true;})?;
    let Some(ticket)=st.tickets.remove(&job.id) else{return Ok(None)};
    st.completing.insert(job.id.clone());
    Ok(Some((ticket,job)))
}
// A definitive stale_ticket rejection means this *first* callback was not
// accepted. Only then (or before sending at all) release the durable notice
// claim; a lost ACK, duplicate or any ambiguous error must never cause replay.
fn finish_completion(st:&mut State,id:&str,epoch:u64,not_sent:bool)->Result<(),String>{
    let still_owned=st.completing.remove(id);
    if not_sent&&still_owned&&st.epoch==epoch&&!st.stopping{
        st.journal.change(|jobs|if let Some(j)=Journal::find_mut(jobs,id){j.notice_attempted=false;})?;
    }
    Ok(())
}
async fn complete_results(s:Shared,host:process::HostLink){
    loop{
        let delay=if lock(&s).tickets.is_empty(){300}else{100};
        sleep(Duration::from_millis(delay)).await;
        let claimed={let mut st=lock(&s);if st.stopping{return;}
            claim_completion(&mut st,Instant::now())
        };
        let claimed=match claimed{Ok(v)=>v,Err(_)=>{diag("deferred/error","Не удалось сохранить статус доставки; результат не отправлен");sleep(Duration::from_secs(2)).await;continue;}};
        if let Some((ticket,job))=claimed{
            let send={let st=lock(&s);!st.stopping&&st.completing.contains(&job.id)&&!ticket.expired(Instant::now(),st.epoch)};
            let not_sent=if send{
                let reply=host.call("dialog.complete",ticket.params(&job),Duration::from_secs(3)).await;
                match reply{
                    Ok(v) if v["accepted"]==true=>{diag("deferred","Ядро приняло результат в исходный диалог; озвучка не подтверждена");false},
                    Err(e) if e=="stale_ticket"=>{diag("deferred","Билет уже недействителен; разрешено обычное уведомление");true},
                    _=>{diag("deferred/error","Доставка не подтверждена; во избежание дубля уведомление не повторяется");false},
                }
            }else{true};
            if finish_completion(&mut lock(&s),&job.id,ticket.epoch,not_sent).is_err(){diag("deferred/error","Не удалось сохранить статус уведомления; результат доступен по запросу");}
        }
    }
}
struct Notice { job:Job, text:String, summary:bool, delivery:String, quiet_hours:Option<(String,String)>, epoch:u64 }
fn take_notice(st:&mut State,now:Instant)->Result<Option<Notice>,String>{
    let cfg=match st.cfg.clone(){Ok(c)=>c,Err(_)=>return Ok(None)};
    if cfg.notification=="off"||st.speech_test_running||!st.notice_ready(now){return Ok(None);}
    let job=match st.journal.jobs.iter().find(|j|j.origin==cfg.origin()&&cfg.permits(&j.agent)&&j.phase.terminal()&&!j.notice_attempted&&!st.tickets.contains_key(&j.id)).cloned(){Some(j)=>j,None=>return Ok(None)};
    let summary=cfg.notification=="summary";
    let text=voice::notice_text(&job,summary);
    st.journal.change(|jobs|if let Some(j)=Journal::find_mut(jobs,&job.id){j.notice_attempted=true;})?;
    st.next_notice=now+NOTICE_COOLDOWN;
    let delivery=if st.capabilities.announce{cfg.delivery.clone()}else{"say".into()};
    Ok(Some(Notice{job,text,summary,delivery,quiet_hours:cfg.quiet_hours,epoch:st.epoch}))
}
async fn deliver_notice(s:&Shared,host:&process::HostLink,notice:Notice){
    if lock(s).epoch!=notice.epoch{return;}
    if notice.delivery=="dialog"&&notice.job.phase==Phase::Done&&notice.job.reply.is_some(){
        let ended={let st=lock(s);st.ended_seq};
        match host.call("dialog.start",json!({"text":voice::opening_text(&notice.job,notice.summary)}),Duration::from_secs(5)).await{
            Ok(v) if v["ok"]==true=>{
                let mut st=lock(s);
                if st.epoch==notice.epoch&&st.ended_seq==ended{st.notice_focus=Some((notice.job.id,Instant::now()+Duration::from_secs(120)));st.idle_after=None;}
                diag("notify/start","Ядро приняло запрос нового диалога; начало прослушивания не подтверждено");
                return;
            }
            // Explicit refusal before speech: it is safe to use the normal
            // announce path only for an absent grant or unsupported profile.
            Ok(v) if v["ok"]==false&&matches!(v["reason"].as_str(),Some("permission_denied"|"unsupported_profile"))=>diag("notify/start","Новый диалог не разрешён или не поддерживается; использую озвучку"),
            Ok(v) if v["ok"]==false=>{diag("notify/start","Новый диалог отклонён ядром; результат сохранён");return;}
            _=>{diag("notify/start","Запуск диалога не подтверждён; повторной озвучки не будет");return;}
        }
    }
    if lock(s).epoch!=notice.epoch{return;}
    if notice.delivery=="say"{let _=say_request(host,&notice.text).await;return;}
    let mut params=json!({"text":notice.text,"respect_night":true});
    if let Some((from,to))=notice.quiet_hours{params["quiet_hours"]=json!({"from":from,"to":to});}
    match host.call("dialog.announce",params,Duration::from_secs(45)).await{
        Ok(Value::Bool(true))=>diag("notify/announce","YaJarvis подтвердил окончание озвучки"),
        Ok(Value::Bool(false))=>diag("notify/announce","YaJarvis пропустил озвучку (тишина, DND или звук выключен)"),
        _=>diag("notify/announce","Озвучка не подтверждена; повторной озвучки не будет"),
    }
}
async fn say_request(host:&process::HostLink,text:&str)->bool{
    diag("notify","Передаю запрос озвучки YaJarvis");
    match host.call("say",json!({"text":text}),Duration::from_secs(3)).await{
        Ok(_)=>{diag("notify","Ядро приняло запрос озвучки (факт воспроизведения не подтверждается API)");true}
        Err(_)=>{diag("notify/error","Ядро не подтвердило запрос озвучки; автоматического повтора не будет");false}
    }
}
async fn notify_results(s:Shared,host:process::HostLink){
    loop{
        sleep(Duration::from_millis(300)).await;
        let snapshot={
            let mut st=lock(&s);
            if st.stopping{return;}
            let now=Instant::now();
            if !st.has_due_notice(now){continue;}
            if st.dialog_rpc {
                if !st.may_probe(now){continue;}
                st.next_dialog_probe=now+DIALOG_PROBE_INTERVAL;
                Some((st.epoch,st.dialog_revision))
            }else{None}
        };
        // No mutex held across a host callback. Only pending notifications
        // cause probes; ordinary speech and Gateway submissions are unchanged.
        let probe=if snapshot.is_some(){
            Some(DialogProbe::classify(host.call("dialog.active",json!({}),DIALOG_PROBE_TIMEOUT).await))
        }else{None};
        let notice={
            let mut st=lock(&s);
            if st.stopping{return;}
            let now=Instant::now();
            if let (Some(snapshot),Some(probe))=(snapshot,probe) {
                if !st.apply_probe(snapshot,probe,now){continue;}
            }
            match take_notice(&mut st,now){
                Ok(Some(text))=>text,
                Ok(None)=>continue,
                Err(_)=>{diag("notify/error","Не удалось сохранить статус уведомления; озвучка не запрошена");st.next_notice=Instant::now()+NOTICE_COOLDOWN;continue;}
            }
        };
        deliver_notice(&s,&host,notice).await;
    }
}

#[tokio::main(flavor="current_thread")]
async fn main()->std::io::Result<()>{
    let root=std::env::current_dir()?;
    process::serve_rpc(move|init,host|Ok(Box::new(Bridge::new(init.settings,init.info,host,root)?))).await
}

#[cfg(test)]
mod tests{
    use super::*;

    use gateway::mock::{self,Mode};
    use std::sync::atomic::Ordering;
    fn setup(dir:&std::path::Path)->(Settings,Identity,Shared,Job){
        let cfg=Settings::parse(json!({"gateway_url":"ws://192.168.1.2:18789","allow_ws":true,"api_token":"test","allowed_agents":"main,codex"}).as_object().unwrap()).unwrap();
        let id=Identity::load(&dir.join("key")).unwrap();
        let mut journal=Journal::open(dir.join("jobs.json")).unwrap();
        let job=Job{id:Uuid::new_v4().to_string(),origin:cfg.origin(),agent:"codex".into(),session:cfg.session("codex",&id.id,"run"),phase:Phase::Queued,created:now_ms(),deadline:u64::MAX,
            sent_at:None,accepted_at:None,completed_at:None,reply:None,reply_truncated:false,detail:String::new(),notice_attempted:false,unknown_acknowledged:false,message:Some("test job".into())};
        journal.change(|jobs|jobs.push(job.clone())).unwrap();
        let state=Arc::new(Mutex::new(State{cfg:Ok(cfg.clone()),token_present:true,epoch:0,journal,connected:true,health:"mock".into(),idle_after:None,next_notice:Instant::now(),dialog_revision:0,dialog_rpc:true,next_dialog_probe:Instant::now(),probe_failed:false,refresh:0,refreshed:0,roster:String::new(),agents:Vec::new(),capabilities:Capabilities::default(),tickets:Tickets::new(),completing:HashSet::new(),turns:Turns::default(),ended_seq:0,notice_focus:None,speech_test_running:false,stopping:false}));
        (cfg,id,state,job)
    }
    fn make_ticket(now:Instant,epoch:u64)->Ticket{
        Ticket::parse(&json!({"continuation":{"ticket":"mock-ticket-opaque","timeout_s":45,"max_bytes":16384}}),now,epoch).unwrap()
    }
    #[test]
    fn new_dialog_summary_respects_opening_length_and_ready_privacy(){
        let dir=tempfile::tempdir().unwrap();let (_,_,_,mut job)=setup(dir.path());
        job.phase=Phase::Done;
        job.reply=Some("В гостиной свет выключен.".into());
        assert_eq!(voice::opening_text(&job,false),"Ответ агента OpenClaw codex готов. Хотите узнать результат?");
        assert_eq!(voice::opening_text(&job,true),"OpenClaw, агент codex: В гостиной свет выключен.");
        job.reply=Some(format!("В гостиной свет выключен. {}конец ответа.", "Длинная строка. ".repeat(100)));
        let excerpt=voice::opening_text(&job,true);
        assert!(excerpt.starts_with("OpenClaw, агент codex: В гостиной свет выключен."));
        assert!(excerpt.ends_with("… Продолжить?"));
        assert!(excerpt.chars().count()<=180);
        assert!(!excerpt.contains("конец ответа"));
        assert!(!voice::opening_text(&job,false).contains("В гостиной"));
        // The separate notification still uses its existing longer excerpt.
        assert!(voice::notice_text(&job,true).chars().count()>excerpt.chars().count());
    }
    #[test]
    fn result_selectors_do_not_fall_back_on_explicit_unknown_or_forbidden_ids(){
        let dir=tempfile::tempdir().unwrap();let (_,_,state,job)=setup(dir.path());
        {
            let mut st=lock(&state);
            st.notice_focus=Some((job.id.clone(),Instant::now()+Duration::from_secs(120)));
            st.journal.change(|jobs|{done(&mut jobs[0],Phase::Done,"ok".into());jobs[0].reply=Some("saved answer".into());}).unwrap();
        }
        assert_eq!(retrieve_result(&state,&json!({"task_id":"","agent":"codex"})).unwrap()["result"],"saved answer");
        assert_eq!(retrieve_result(&state,&json!({"task_id":format!(" {} ",job.id),"agent":" codex "})).unwrap()["task_id"],job.id);
        for args in [json!({"task_id":"unknown"}),json!({"task_id":job.id,"agent":"main"}),json!({"agent":"unapproved"}),json!({"task_id":42}),json!({"agent":[]})]{
            assert!(retrieve_result(&state,&args).is_err(),"an explicit invalid selector cannot read a different task");
        }
        assert_eq!(lock(&state).journal.jobs.len(),1);
    }
    #[test]
    fn blank_optional_agent_uses_allowlisted_default(){
        let dir=tempfile::tempdir().unwrap();let (_,id,state,_)=setup(dir.path());
        let (queued,_)=enqueue_job(&state,&id.id,&json!({"message":"read status","agent":"  "}),None,0).unwrap();
        assert_eq!(queued["agent"],"main");
        assert!(enqueue_job(&state,&id.id,&json!({"message":"read status","agent":"unapproved"}),None,0).is_err());
        assert!(enqueue_job(&state,&id.id,&json!({"message":"read status","agent":false}),None,0).is_err());
        assert_eq!(lock(&state).journal.jobs.len(),2);
    }
    #[tokio::test]
    async fn deferred_job_is_submitted_once_and_completed_without_global_notice(){
        let dir=tempfile::tempdir().unwrap();
        let (cfg,id,state,job)=setup(dir.path());
        let now=Instant::now();let queued=status_json(&job);
        let deferred=await_job(&state,queued,0,Some(make_ticket(now,0)),0).await.unwrap();
        assert_eq!(deferred["deferred"],true);
        assert!(!deferred.to_string().contains("mock-ticket-opaque"));
        assert!(!fs::read_to_string(dir.path().join("jobs.json")).unwrap().contains("mock-ticket-opaque"));
        let server=mock::start(Mode::Normal).await;
        let mut gw=Gateway::connect_mock(server.addr,&cfg,&id,&dir.path().join("token")).await.unwrap();
        submit(&mut gw,&state,0,job.clone()).await.unwrap();
        poll(&mut gw,&state,&cfg,&job).await.unwrap();poll(&mut gw,&state,&cfg,&job).await.unwrap();
        let mut st=lock(&state);st.idle_after=Some(now);st.next_notice=now;
        assert!(take_notice(&mut st,now).unwrap().is_none());
        let (ticket,finished)=claim_completion(&mut st,Instant::now()).unwrap().unwrap();
        assert_eq!(ticket.params(&finished)["ticket"],"mock-ticket-opaque");
        assert!(ticket.params(&finished)["result"].as_str().unwrap().contains("mock result"));
        assert!(claim_completion(&mut st,Instant::now()).unwrap().is_none());
        finish_completion(&mut st,&job.id,0,false).unwrap(); // accepted or unknown outcome: never replay
        assert!(take_notice(&mut st,now+Duration::from_secs(60)).unwrap().is_none());
        assert!(st.journal.jobs[0].notice_attempted);
        assert_eq!(server.submits.load(Ordering::SeqCst),1);
        drop(st);drop(gw);server.task.await.unwrap();
    }
    #[tokio::test]
    async fn inline_result_does_not_arm_ticket_and_old_core_returns_status(){
        let dir=tempfile::tempdir().unwrap();let (_,_,state,job)=setup(dir.path());
        let queued=status_json(&job);let now=Instant::now();
        assert_eq!(await_job(&state,queued.clone(),0,None,0).await.unwrap()["status"],"queued");
        lock(&state).journal.change(|jobs|{let j=&mut jobs[0];done(j,Phase::Done,"ok".into());j.reply=Some("inline".into());}).unwrap();
        let reply=await_job(&state,queued,0,Some(make_ticket(now,0)),0).await.unwrap();
        assert_eq!(reply["result"],"inline");assert!(lock(&state).tickets.is_empty());
        assert!(lock(&state).journal.jobs[0].notice_attempted);
    }
    #[test]
    fn stale_ticket_allows_one_fallback_but_manual_result_prevents_it(){
        for manual in [false,true]{
            let dir=tempfile::tempdir().unwrap();let (_,_,state,job)=setup(dir.path());let now=Instant::now();
            {let mut st=lock(&state);st.idle_after=Some(now);st.next_notice=now;st.tickets.insert(job.id.clone(),make_ticket(now,0));
                st.journal.change(|jobs|{done(&mut jobs[0],Phase::Done,"ok".into());jobs[0].reply=Some("result".into());}).unwrap();
                assert!(claim_completion(&mut st,now).unwrap().is_some());}
            if manual{assert_eq!(retrieve_result(&state,&json!({"task_id":job.id})).unwrap()["result"],"result");}
            let mut st=lock(&state);finish_completion(&mut st,&job.id,0,true).unwrap();
            assert_eq!(take_notice(&mut st,now+Duration::from_secs(10)).unwrap().is_some(),!manual);
            assert!(take_notice(&mut st,now+Duration::from_secs(90)).unwrap().is_none());
        }
    }
    #[test]
    fn closed_or_expired_ticket_releases_only_notification_not_task(){
        for ended in [false,true]{
            let dir=tempfile::tempdir().unwrap();let (_,_,state,job)=setup(dir.path());let now=Instant::now();let mut st=lock(&state);
            st.tickets.insert(job.id.clone(),make_ticket(now,0));st.idle_after=Some(now);st.next_notice=now;
            st.journal.change(|jobs|done(&mut jobs[0],Phase::Done,"ok".into())).unwrap();
            if ended{st.event("dialog.ended",now);}
            assert!(claim_completion(&mut st,now+Duration::from_secs(45)).unwrap().is_none());
            assert!(st.tickets.is_empty());assert!(take_notice(&mut st,now+Duration::from_secs(46)).unwrap().is_some());
            assert_eq!(st.journal.jobs.len(),1);
        }
    }
    #[test]
    fn identical_turn_call_deduplicates_before_admission_even_after_completion(){
        let dir=tempfile::tempdir().unwrap();let (_,id,state,_)=setup(dir.path());
        lock(&state).cfg.as_mut().unwrap().persistent=false;
        let args=json!({"agent":"main","message":"read status"});
        let (first,dup)=enqueue_job(&state,&id.id,&args,Some(12),0).unwrap();assert!(!dup);
        let (second,dup)=enqueue_job(&state,&id.id,&args,Some(12),0).unwrap();assert!(dup);
        assert_eq!(first["task_id"],second["task_id"]);
        let fid=first["task_id"].as_str().unwrap();
        update_job(&state,fid,|j|done(j,Phase::Done,"ok".into())).unwrap();
        assert!(enqueue_job(&state,&id.id,&args,Some(12),0).unwrap().1);
        let (new,dup)=enqueue_job(&state,&id.id,&args,Some(13),0).unwrap();assert!(!dup);assert_ne!(new["task_id"],first["task_id"]);
        assert!(!enqueue_job(&state,&id.id,&json!({"agent":"codex","message":"read status"}),Some(12),0).unwrap().1);
        assert_eq!(lock(&state).journal.jobs.len(),4);
    }
    #[test]
    fn ticket_limits_and_utf8_and_backend_status(){
        let dir=tempfile::tempdir().unwrap();let (_,_,_,mut job)=setup(dir.path());let now=Instant::now();
        let ticket=Ticket::parse(&json!({"continuation":{"ticket":"opaque","max_bytes":128,"timeout_s":120}}),now,0).unwrap();
        job.phase=Phase::Done;job.reply=Some("привет🚀 ".repeat(300));
        let params=ticket.params(&job);assert!(params["result"].as_str().unwrap().len()<=128);
        assert!(!ticket.expired(now+Duration::from_secs(93),0));assert!(ticket.expired(now+Duration::from_secs(94),0));
        assert!(Ticket::parse(&json!({"continuation":{"ticket":"","max_bytes":128,"timeout_s":45}}),now,0).is_none());
        assert_eq!(backend_text(&json!({"status":"done","result":"answer"})),"answer");
        assert!(backend_text(&json!({"status":"running","agent":"main"})).contains("Не запускайте"));
    }
    #[test]
    fn text_panel_notice_does_not_wait_for_dialog_end(){
        let dir=tempfile::tempdir().unwrap();
        let (_,_,state,job)=setup(dir.path());
        let now=Instant::now();
        let mut st=lock(&state);
        st.idle_after=Some(now+DIALOG_IDLE_GRACE);
        st.journal.change(|jobs|{let j=Journal::find_mut(jobs,&job.id).unwrap();done(j,Phase::Done,"ok".into());j.reply=Some("test reply".into());}).unwrap();
        st.hold_notice(now,2500);
        assert!(take_notice(&mut st,now+Duration::from_secs(3)).unwrap().is_none());
        let notice=take_notice(&mut st,now+Duration::from_secs(7)).unwrap().unwrap();
        assert!(notice.text.contains("codex"));
        assert!(!notice.text.contains("test reply")); // ready mode
        assert!(take_notice(&mut st,now+Duration::from_secs(60)).unwrap().is_none());
        assert!(st.journal.jobs[0].notice_attempted);
        assert!(Journal::open(dir.path().join("jobs.json")).unwrap().jobs[0].notice_attempted);
    }
    #[test]
    fn voice_notice_waits_until_dialog_ended(){
        let dir=tempfile::tempdir().unwrap();
        let (_,_,state,job)=setup(dir.path());
        let now=Instant::now();
        let mut st=lock(&state);
        st.idle_after=Some(now);
        st.event("dialog.listening",now);
        st.hold_notice(now,2500);
        st.journal.change(|jobs|{let j=Journal::find_mut(jobs,&job.id).unwrap();done(j,Phase::Done,"ok".into());j.reply=Some("test reply".into());}).unwrap();
        st.cfg.as_mut().unwrap().notification="summary".into();
        assert!(take_notice(&mut st,now+Duration::from_secs(60)).unwrap().is_none());
        // A speaking-end alone is not the end of the dialogue.
        st.event("dialog.speaking_end",now+Duration::from_secs(60));
        assert!(take_notice(&mut st,now+Duration::from_secs(61)).unwrap().is_none());
        st.event("dialog.ended",now+Duration::from_secs(62));
        assert!(take_notice(&mut st,now+Duration::from_secs(63)).unwrap().is_none());
        assert!(take_notice(&mut st,now+Duration::from_secs(65)).unwrap().unwrap().text.contains("test reply"));
    }
    #[test]
    fn disabled_or_already_retrieved_notice_is_not_claimed(){
        let dir=tempfile::tempdir().unwrap();
        let (_,_,state,job)=setup(dir.path());
        let now=Instant::now();
        let mut st=lock(&state);
        st.idle_after=Some(now);
        st.journal.change(|jobs|done(Journal::find_mut(jobs,&job.id).unwrap(),Phase::Done,"ok".into())).unwrap();
        st.cfg.as_mut().unwrap().notification="off".into();
        assert!(take_notice(&mut st,now+Duration::from_secs(10)).unwrap().is_none());
        assert!(!st.journal.jobs[0].notice_attempted);
        st.cfg.as_mut().unwrap().notification="ready".into();
        st.journal.change(|jobs|jobs[0].notice_attempted=true).unwrap();
        assert!(take_notice(&mut st,now+Duration::from_secs(20)).unwrap().is_none());
    }
    #[test]
    fn dialog_probe_recovers_missed_end_without_speaking_early(){
        let dir=tempfile::tempdir().unwrap();
        let (_,_,state,job)=setup(dir.path());
        let now=Instant::now();
        let mut st=lock(&state);
        st.idle_after=Some(now);
        st.journal.change(|jobs|done(Journal::find_mut(jobs,&job.id).unwrap(),Phase::Done,"ok".into())).unwrap();
        assert!(st.may_probe(now));
        let snapshot=(st.epoch,st.dialog_revision);
        assert!(!st.apply_probe(snapshot,DialogProbe::Active,now));
        assert!(take_notice(&mut st,now).unwrap().is_none());
        assert!(!st.journal.jobs[0].notice_attempted);
        // No dialog.ended event arrives. An idle probe discovers the end.
        let ended=now+Duration::from_secs(2);
        assert!(!st.apply_probe(snapshot,DialogProbe::Idle,ended));
        assert!(!st.may_probe(ended+Duration::from_secs(1)));
        assert!(take_notice(&mut st,ended).unwrap().is_none());
        let ready=ended+DIALOG_IDLE_GRACE;
        assert!(st.apply_probe(snapshot,DialogProbe::Idle,ready));
        assert!(take_notice(&mut st,ready).unwrap().is_some());
        assert!(!st.has_due_notice(ready+NOTICE_COOLDOWN));
    }
    #[test]
    fn stale_dialog_probe_cannot_override_new_dialog_or_settings(){
        let dir=tempfile::tempdir().unwrap();
        let (_,_,state,_)=setup(dir.path());
        let now=Instant::now();
        let mut st=lock(&state);
        st.idle_after=Some(now);
        let snapshot=(st.epoch,st.dialog_revision);
        st.event("dialog.listening",now);
        assert!(!st.apply_probe(snapshot,DialogProbe::Idle,now));
        assert!(st.idle_after.is_none());
        let snapshot=(st.epoch,st.dialog_revision);
        st.epoch+=1;
        assert!(!st.apply_probe(snapshot,DialogProbe::Idle,now));
        assert!(st.idle_after.is_none());
    }
    #[test]
    fn probe_error_defers_and_legacy_method_rejection_falls_back(){
        let dir=tempfile::tempdir().unwrap();
        let (_,_,state,job)=setup(dir.path());
        let now=Instant::now();
        let mut st=lock(&state);
        st.idle_after=Some(now);
        st.journal.change(|jobs|done(Journal::find_mut(jobs,&job.id).unwrap(),Phase::Done,"ok".into())).unwrap();
        let snapshot=(st.epoch,st.dialog_revision);
        assert_eq!(DialogProbe::classify(Ok(json!(true))),DialogProbe::Active);
        assert_eq!(DialogProbe::classify(Ok(json!(false))),DialogProbe::Idle);
        assert_eq!(DialogProbe::classify(Ok(Value::Null)),DialogProbe::Unknown);
        assert_eq!(DialogProbe::classify(Err("timeout".into())),DialogProbe::Unknown);
        assert!(!st.apply_probe(snapshot,DialogProbe::Unknown,now));
        assert!(!st.may_probe(now+Duration::from_secs(2)));
        assert!(!st.journal.jobs[0].notice_attempted);
        let rejection=DialogProbe::classify(Err("Метод «dialog.active» недоступен плагину".into()));
        assert_eq!(rejection,DialogProbe::Unsupported);
        assert!(st.apply_probe(snapshot,rejection,now+DIALOG_PROBE_ERROR_BACKOFF));
        assert!(!st.dialog_rpc);
        assert!(take_notice(&mut st,now+DIALOG_PROBE_ERROR_BACKOFF).unwrap().is_some());
    }
    #[test]
    fn dialog_probe_only_runs_for_pending_enabled_notices(){
        let dir=tempfile::tempdir().unwrap();
        let (_,_,state,job)=setup(dir.path());
        let now=Instant::now();
        let mut st=lock(&state);
        assert!(!st.may_probe(now)); // active task, no result
        st.journal.change(|jobs|done(Journal::find_mut(jobs,&job.id).unwrap(),Phase::Done,"ok".into())).unwrap();
        st.cfg.as_mut().unwrap().notification="off".into();
        assert!(!st.may_probe(now));
        st.cfg.as_mut().unwrap().notification="ready".into();
        st.hold_notice(now,0);
        assert!(!st.may_probe(now));
        assert!(st.may_probe(now+TOOL_NOTICE_GRACE));
    }
    #[tokio::test]
    async fn real_ws_async_accept_timeout_and_result(){
        let dir=tempfile::tempdir().unwrap();
        let (cfg,id,state,job)=setup(dir.path());
        let server=mock::start(Mode::Normal).await;
        let mut gw=Gateway::connect_mock(server.addr,&cfg,&id,&dir.path().join("token")).await.unwrap();
        submit(&mut gw,&state,0,job.clone()).await.unwrap();
        assert_eq!(lock(&state).journal.jobs[0].phase,Phase::Running);
        poll(&mut gw,&state,&cfg,&job).await.unwrap();
        assert_eq!(lock(&state).journal.jobs[0].phase,Phase::Running);
        poll(&mut gw,&state,&cfg,&job).await.unwrap();
        assert_eq!(lock(&state).journal.jobs[0].phase,Phase::Done);
        assert_eq!(lock(&state).journal.jobs[0].reply.as_deref(),Some("mock result"));
        assert_eq!(server.submits.load(Ordering::SeqCst),1);
        drop(gw);server.task.await.unwrap();
    }
    #[tokio::test]
    async fn lost_ack_is_not_replayed(){
        let dir=tempfile::tempdir().unwrap();
        let (cfg,id,state,job)=setup(dir.path());
        let server=mock::start(Mode::LostAck).await;
        let mut gw=Gateway::connect_mock(server.addr,&cfg,&id,&dir.path().join("token")).await.unwrap();
        assert!(submit(&mut gw,&state,0,job.clone()).await.is_err());
        assert_eq!(lock(&state).journal.jobs[0].phase,Phase::Uncertain);
        assert!(candidates(&state,&cfg).0.is_empty());
        // Even direct accidental invocation of submit on this job cannot send twice.
        submit(&mut gw,&state,0,job).await.unwrap();
        assert_eq!(server.submits.load(Ordering::SeqCst),1);
        drop(gw);server.task.await.unwrap();
    }
    #[tokio::test]
    async fn invalid_token_does_not_leak(){
        let dir=tempfile::tempdir().unwrap();
        let (cfg,id,_,_)=setup(dir.path());
        let server=mock::start(Mode::RejectAuth).await;
        let result=Gateway::connect_mock(server.addr,&cfg,&id,&dir.path().join("token")).await;
        let e=result.err().expect("auth must fail");
        assert!(e.contains("AUTH_TOKEN_MISMATCH"));
        assert!(!e.contains("secret token"));
        assert_eq!(server.submits.load(Ordering::SeqCst),0);
        server.task.await.unwrap();
    }
    #[tokio::test]
    async fn empty_result_and_invalid_json(){
        for mode in [Mode::Empty,Mode::BadJson] {
            let dir=tempfile::tempdir().unwrap();
            let (cfg,id,state,job)=setup(dir.path());
            let server=mock::start(mode).await;
            let mut gw=Gateway::connect_mock(server.addr,&cfg,&id,&dir.path().join("token")).await.unwrap();
            let r=submit(&mut gw,&state,0,job.clone()).await;
            if matches!(mode,Mode::BadJson){
                assert!(r.is_err());assert_eq!(lock(&state).journal.jobs[0].phase,Phase::Uncertain);
            }else{
                r.unwrap();poll(&mut gw,&state,&cfg,&job).await.unwrap();poll(&mut gw,&state,&cfg,&job).await.unwrap();
                assert_eq!(lock(&state).journal.jobs[0].phase,Phase::Done);
                assert!(lock(&state).journal.jobs[0].reply.is_none());
            }
            assert_eq!(server.submits.load(Ordering::SeqCst),1);
            drop(gw);server.task.await.unwrap();
        }
    }
    #[tokio::test]
    async fn network_timeout_no_retry(){
        let dir=tempfile::tempdir().unwrap();
        let (cfg,id,_,job)=setup(dir.path());
        let server=mock::start(Mode::SlowAck).await;
        let mut gw=Gateway::connect_mock(server.addr,&cfg,&id,&dir.path().join("token")).await.unwrap();
        let res=gw.rpc("agent",json!({"agentId":job.agent,"sessionKey":job.session,"idempotencyKey":job.id,"message":"test","deliver":false}),Duration::from_millis(100)).await;
        assert!(matches!(res,Err(gateway::RpcError::Transport)));
        assert_eq!(server.submits.load(Ordering::SeqCst),1);
        drop(gw);server.task.await.unwrap();
    }
    #[test] fn persistent_recovery_does_not_resubmit(){
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("jobs.json");
        let mut journal=Journal::open(path.clone()).unwrap();
        let mk=|id:&str,phase:Phase|Job{id:id.into(),origin:"ws://192.168.1.1/".into(),agent:"main".into(),session:"s".into(),phase,
            created:1,deadline:u64::MAX,sent_at:None,accepted_at:None,completed_at:None,reply:None,reply_truncated:false,detail:String::new(),notice_attempted:false,unknown_acknowledged:false,message:Some("secret request".into())};
        journal.change(|jobs|{jobs.push(mk("a",Phase::Queued));jobs.push(mk("b",Phase::Uncertain));}).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("secret request"));
        let loaded=Journal::open(path).unwrap();
        assert_eq!(loaded.jobs[0].phase,Phase::Cancelled);
        assert_eq!(loaded.jobs[1].phase,Phase::Uncertain);
        assert!(loaded.jobs.iter().all(|j|j.message.is_none()));
    }
    #[test] fn agent_sessions_isolate(){
        let cfg=Settings::parse(json!({"gateway_url":"ws://192.168.1.2:18789","allow_ws":true,"api_token":"test","allowed_agents":"main,codex"}).as_object().unwrap()).unwrap();
        let dev="a".repeat(64);
        assert_ne!(cfg.session("main",&dev,"a"),cfg.session("codex",&dev,"a"));
        assert_eq!(cfg.session("main",&dev,"a"),cfg.session("main",&dev,"b"));
    }
}
