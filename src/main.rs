mod config;
mod gateway;
mod store;

use config::Settings;
use gateway::{Gateway, Identity, Observation, observe, DEVICE_TOKEN_FILE};
use jarvis_plugin_sdk::{Map, Plugin, Response, Value, json, process};
use store::{Job, Journal, Phase, now_ms, cap_text};
use std::{fs, path::PathBuf, sync::{Arc, Mutex, MutexGuard}, time::Duration};
use tokio::{sync::Notify, time::{Instant, sleep}};
use uuid::Uuid;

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
                j.origin == cfg.origin() && cfg.permits(&j.agent) && j.phase.terminal() && !j.notice_attempted))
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
struct Bridge { state: Shared, wake: Arc<Notify>, identity: Identity, root: PathBuf, host: process::HostLink }
impl Bridge {
    fn new(settings: Map<String, Value>, host: process::HostLink, root: PathBuf) -> Result<Self,String> {
        let identity = Identity::load(&root.join("device-key.bin"))?;
        let journal = Journal::open(root.join("jobs.json"))?;
        let supplied=token_present(&settings);
        let cfg = Settings::parse(&settings);
        let health = cfg.as_ref().err().cloned().unwrap_or_else(||"Подключение устанавливается".into());
        diag("init", &format!("{} {}; {}",BUILD_ID,token_status(supplied),health));
        let state = Arc::new(Mutex::new(State {
            cfg, token_present:supplied, epoch:0,journal,connected:false,health,idle_after:Some(Instant::now()+DIALOG_IDLE_GRACE),
            next_notice:Instant::now(),dialog_revision:0,dialog_rpc:true,next_dialog_probe:Instant::now(),probe_failed:false,
            refresh:0,refreshed:0,roster:String::new(),stopping:false,
        }));
        let wake = Arc::new(Notify::new());
        tokio::spawn(supervise(state.clone(),wake.clone(),identity.clone(),root.clone()));
        tokio::spawn(notify_results(state.clone(),host.clone()));
        Ok(Self { state,wake,identity,root,host })
    }
    fn enqueue(&self, args: &Value) -> Result<Value,String> {
        let mut st = lock(&self.state);
        let cfg = st.cfg.as_ref().map_err(Clone::clone)?.clone();
        if !st.connected { return Err(format!("OpenClaw не подключён: {}. Задача не отправлена.",st.health)); }
        let message = args["message"].as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 16_000)
            .ok_or("Укажите непустое сообщение до 16000 байт")?;
        let agent = match args.get("agent") {
            None | Some(Value::Null) => cfg.default_agent.clone(),
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_owned(),
            _ => return Err("Некорректный ID агента".into()),
        };
        if !cfg.permits(&agent) {
            // Do not echo model-supplied values (which may contain secrets).
            diag("agent", "Отклонён локально: ID не разрешён; задача не отправлена");
            return Err(format!("Агент не разрешён. Задача не отправлена. Допустимые ID: {}",cap_text(&cfg.allowed.join(", "),175)));
        }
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
        let job = Job { id:id.clone(),origin:cfg.origin(),agent:agent.clone(),session:cfg.session(&agent,&self.identity.id,&id),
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
        // Do not infer Live from a tool call: text panel calls are identical.
        // Leave the actual dialog event gate intact and hold any notice until
        // after the inline observation and the model's immediate reply.
        st.hold_notice(Instant::now(),cfg.inline_wait_ms);
        self.wake.notify_one();
        Ok(json!({"task_id":id,"agent":agent,"status":"queued",
            "message":"Задача поставлена в локальную очередь. Не повторяй запрос. После завершения можно вызвать openclaw_result; при разрешённых уведомлениях Джарвис сообщит о готовности."}))
    }

    async fn submit_tool(&self,args:&Value)->Result<Value,String>{
        let queued=self.enqueue(args)?;
        let id=queued["task_id"].as_str().ok_or("Нет task_id")?.to_owned();
        let wait={let st=lock(&self.state);st.cfg.as_ref().map(|c|c.inline_wait_ms).unwrap_or(0)};
        if wait==0{return Ok(queued);}
        let end=Instant::now()+Duration::from_millis(wait);
        loop {
            let job={let st=lock(&self.state);st.journal.jobs.iter().find(|j|j.id==id).cloned()};
            if job.as_ref().is_some_and(|j|j.phase.terminal()){
                return self.result(&json!({"task_id":id}));
            }
            if Instant::now()>=end {
                return Ok(job.as_ref().map(status_json).unwrap_or(queued));
            }
            sleep(Duration::from_millis(100)).await;
        }
    }
    fn result(&self,args:&Value) -> Result<Value,String> {
        let mut st=lock(&self.state);
        let cfg=st.cfg.as_ref().map_err(Clone::clone)?.clone();
        let agent=args.get("agent").filter(|v|!v.is_null()).map(|v| v.as_str().ok_or("Некорректный agent")).transpose()?;
        let id=args.get("task_id").filter(|v|!v.is_null()).map(|v|v.as_str().ok_or("Некорректный task_id")).transpose()?;
        if agent.is_some_and(|a|!cfg.permits(a)) {return Err("Агент не разрешён".into());}
        let job=st.journal.jobs.iter().rev().find(|j| j.origin==cfg.origin() && cfg.permits(&j.agent)
            && agent.is_none_or(|a| j.agent==a) && id.is_none_or(|id|j.id==id)).cloned()
            .ok_or("Нет подходящей задачи в журнале")?;
        // If the user already fetched the final result, don't announce it later.
        if job.phase.terminal() && !job.notice_attempted {
            st.journal.change(|jobs|if let Some(j)=Journal::find_mut(jobs,&job.id){j.notice_attempted=true;})?;
        }
        st.hold_notice(Instant::now(),0);
        Ok(status_json(&job))
    }
    fn event(&self,p:&Value) {
        let mut st=lock(&self.state);
        if let Some(kind)=p["type"].as_str(){st.event(kind,Instant::now());}
    }
    async fn panel(&self,p:&Value) -> Result<Value,String> {
        match p["action"].as_str() {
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
                Ok(json!({"message":cap_text(&format!("{}. {}. {}. Озвучка: {voice_status}; ожидает {pending}; {dialog_mode}. Логи: фильтр openclaw-async.",token_status(st.token_present),config_status,st.health),480)}))
            }
            Some("test-speech")=>{
                diag("notify/test","Запрошена тестовая озвучка");
                match say_request(&self.host,"Проверка голосового уведомления OpenClaw. Джарвис на связи.").await {
                    true=>Ok(json!({"message":"Запрос озвучки принят ядром. Проверьте, прозвучала ли фраза. Если колонка занята, YaJarvis может её пропустить."})),
                    false=>Ok(json!({"message":"Ядро не подтвердило запрос озвучки. Проверьте лог openclaw-async."})),
                }
            }
            Some("task-status")=>{
                let st=lock(&self.state);
                let mut lines=vec![st.health.clone()];
                if let Ok(cfg)=&st.cfg {
                    for j in st.journal.jobs.iter().rev().filter(|j|j.origin==cfg.origin() && cfg.permits(&j.agent)).take(5) {
                        lines.push(format!("{} / {}: {}",j.agent,&j.id[..8],j.detail));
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
                let mut st=lock(&self.state);
                if st.journal.jobs.iter().any(|j|j.phase.active()) {
                    return Err("Сначала дождитесь завершения активных задач или окончания наблюдения".into());
                }
                match fs::remove_file(self.root.join(DEVICE_TOKEN_FILE)){
                    Ok(())=>(),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                    Err(_)=>return Err("Не удалось удалить токен устройства".into()),
                }
                st.epoch+=1;st.connected=false;st.health="Переподключение с настроенным Gateway token".into();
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
                "description":"Поставить явно адресованный OpenClaw или сложный запрос в очередь выбранного агента. Быстро возвращает task_id, не финальный ответ. Не повторять при неопределённом состоянии. Обычный разговор не передавать.",
                "parameters":{"type":"object","properties":{"message":{"type":"string","description":"Текст задачи без транскрипта всего разговора"},"agent":{"type":"string","description":"Точный ID разрешённого агента; при продолжении укажи того же агента"}},"required":["message"]}}),
            json!({"type":"function","name":"openclaw_result",
                "description":"Получить состояние или финальный ответ ранее поставленной задачи, не запускать новую. Без параметров — последняя задача; при известном ID укажи task_id.",
                "parameters":{"type":"object","properties":{"task_id":{"type":"string"},"agent":{"type":"string"}}}})
        ]
    }
    fn configure(&self,settings:Map<String,Value>){
        let cfg=Settings::parse(&settings);
        let supplied=token_present(&settings);
        let mut st=lock(&self.state);
        if st.cfg==cfg && st.token_present==supplied{return;}
        st.token_present=supplied;
        diag("config",&format!("{}; {}",token_status(supplied),cfg.as_ref().err().map(String::as_str).unwrap_or("Настройки OK")));
        st.cfg=cfg;st.epoch+=1;st.connected=false;st.roster.clear();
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
                "tool" if params["name"]=="ask_openclaw"=>self.submit_tool(&params["arguments"]).await,
                "tool" if params["name"]=="openclaw_result"=>self.result(&params["arguments"]),
                "tool"=>Err("Неизвестный инструмент".into()),
                "event"=>{self.event(&params);Ok(Value::Null)},
                "panel.action"=>self.panel(&params).await,
                _=>Ok(Value::Null),
            }
        })
    }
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
            st.roster.clear();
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
                let roster=if gw.can_list {
                    match gw.rpc("agents.list",json!({}),Duration::from_secs(3)).await{
                        Ok(v)=>{
                            let agents=v["agents"].as_array().into_iter().flatten().filter_map(|a|a["id"].as_str())
                                .filter(|a|config::name_ok(a)).collect::<Vec<_>>();
                            if agents.is_empty(){"Gateway не вернул список агентов".into()}else{format!("Агенты: {}",agents.join(", "))}
                        }
                        Err(e) if e.disconnected()=>{disconnected(&s,epoch,e.public());break;}
                        Err(_)=>"agents.list не разрешён; используйте ручной список".into(),
                    }
                }else{"agents.list не объявлен; используйте ручной список".into()};
                diag("agents.list",if roster.starts_with("Агенты:"){"Список агентов получен"}else{"Список агентов не получен"});
                let mut st=lock(&s);if st.epoch==epoch{st.roster=roster;st.refreshed=refresh;}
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
// Claim the notice durably before calling the host. A host ACK only confirms
// scheduling; it does not prove that the loudspeaker actually played it.
fn take_notice(st:&mut State,now:Instant)->Result<Option<String>,String>{
    let cfg=match st.cfg.clone(){Ok(c)=>c,Err(_)=>return Ok(None)};
    if cfg.notification=="off"||!st.notice_ready(now){return Ok(None);}
    let job=match st.journal.jobs.iter().find(|j|j.origin==cfg.origin()&&cfg.permits(&j.agent)&&j.phase.terminal()&&!j.notice_attempted).cloned(){Some(j)=>j,None=>return Ok(None)};
    let text=match job.phase{
        Phase::Done if cfg.notification=="summary"&&job.reply.is_some()=>format!("OpenClaw, агент {}: {}",job.agent,cap_text(job.reply.as_deref().unwrap_or(""),500)),
        Phase::Done if job.reply.is_none()=>format!("Задача агента {} завершена; текст ответа не получен.",job.agent),
        Phase::Done=>format!("Ответ агента {} готов. Можете попросить меня прочитать результат.",job.agent),
        Phase::Cancelled=>format!("Задача агента {} не была отправлена.",job.agent),
        Phase::Failed=>format!("Задача агента {} завершилась ошибкой.",job.agent),
        _=>format!("Не удалось подтвердить результат задачи агента {}. Она могла продолжить выполнение.",job.agent),
    };
    st.journal.change(|jobs|if let Some(j)=Journal::find_mut(jobs,&job.id){j.notice_attempted=true;})?;
    st.next_notice=now+NOTICE_COOLDOWN;
    Ok(Some(text))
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
        let _=say_request(&host,&notice).await;
    }
}

#[tokio::main(flavor="current_thread")]
async fn main()->std::io::Result<()>{
    let root=std::env::current_dir()?;
    process::serve_rpc(move|init,host|Ok(Box::new(Bridge::new(init.settings,host,root)?))).await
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
        let state=Arc::new(Mutex::new(State{cfg:Ok(cfg.clone()),token_present:true,epoch:0,journal,connected:true,health:"mock".into(),idle_after:None,next_notice:Instant::now(),dialog_revision:0,dialog_rpc:true,next_dialog_probe:Instant::now(),probe_failed:false,refresh:0,refreshed:0,roster:String::new(),stopping:false}));
        (cfg,id,state,job)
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
        assert!(notice.contains("codex"));
        assert!(!notice.contains("test reply")); // ready mode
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
        assert!(take_notice(&mut st,now+Duration::from_secs(65)).unwrap().unwrap().contains("test reply"));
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
