use serde_json::{Map, Value};
use std::net::IpAddr;
use url::{Host, Url};

#[derive(Clone, PartialEq, Eq)]
pub struct Settings {
    pub url: Url,
    pub token: String,
    pub ca_pem: String,
    pub default_agent: String,
    pub allowed: Vec<String>,
    pub persistent: bool,
    pub label: String,
    pub notification: String,
    pub delivery: String,
    pub deferred: bool,
    pub backend_agent: String,
    pub backend_wait_ms: u64,
    pub quiet_hours: Option<(String,String)>,
    pub observe_minutes: u64,
    pub inline_wait_ms: u64,
}

pub fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}
pub fn parse_allowed(raw:&str)->Result<Vec<String>,String>{
    let mut agents:Vec<String>=raw.split(|c:char|c==','||c==';'||c.is_whitespace())
        .filter(|s|!s.is_empty()).map(str::to_owned).collect();
    agents.sort();agents.dedup();
    if agents.is_empty()||agents.len()>64||!agents.iter().all(|id|name_ok(id)){
        return Err("Укажите 1–64 разрешённых агента: ID из a-z, 0-9, _ и -".into());
    }
    Ok(agents)
}
fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private(),
        IpAddr::V6(v) => (v.segments()[0] & 0xfe00) == 0xfc00,
    }
}
pub fn parse_url(raw: &str, allow_ws: bool) -> Result<Url, String> {
    let mut url = Url::parse(raw.trim()).map_err(|_| "Неверный URL Gateway")?;
    let scheme = match url.scheme() {
        "http" | "ws" => "ws",
        "https" | "wss" => "wss",
        _ => return Err("Допустимы ws, wss, http, https".into()),
    };
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some()
        || !url.username().is_empty() || url.password().is_some()
    {
        return Err("Укажите URL Gateway без пути, query и учётных данных".into());
    }
    let host = url.host().ok_or("Не указан хост")?;
    let literal = match host {
        Host::Ipv4(v) => Some(IpAddr::V4(v)),
        Host::Ipv6(v) => Some(IpAddr::V6(v)),
        Host::Domain(_) => None,
    };
    if literal.is_some_and(|ip| !private_ip(ip)) {
        return Err("Gateway должен находиться в частной сети".into());
    }
    if scheme == "ws" && (!allow_ws || literal.is_none()) {
        return Err("WS разрешён только с явным согласием и частным IP; используйте WSS".into());
    }
    url.set_scheme(scheme).map_err(|_| "Неверная схема")?;
    Ok(url)
}
fn clock_ok(s:&str)->bool {
    let b=s.as_bytes(); b.len()==5&&b[2]==b':'&&b.iter().enumerate().all(|(i,c)|i==2||c.is_ascii_digit())
        && s[..2].parse::<u8>().is_ok_and(|n|n<24)&&s[3..].parse::<u8>().is_ok_and(|n|n<60)
}
impl Settings {
    pub fn parse(m: &Map<String, Value>) -> Result<Self, String> {
        let s = |k: &str, d: &str| m.get(k).and_then(Value::as_str).unwrap_or(d).trim().to_owned();
        let url = parse_url(&s("gateway_url", ""), m.get("allow_ws").and_then(Value::as_bool).unwrap_or(false))?;
        let token = s("api_token", "");
        if token.is_empty() || token.len() > 4096 || token.contains('|') {
            return Err("Укажите действительный Gateway token".into());
        }
        let ca_pem=s("gateway_ca_pem","");
        if ca_pem.len()>64*1024 || ca_pem.contains("PRIVATE KEY") {
            return Err("Поле CA должно содержать только публичные сертификаты PEM".into());
        }
        let default_agent = s("default_agent", "main");
        let allowed=parse_allowed(&s("allowed_agents","main"))?;
        if !allowed.contains(&default_agent){
            return Err("Агент по умолчанию не разрешён. Выберите его из списка.".into());
        }
        // The panel may save an empty text field. Use the documented safe
        // defaults for optional session/notification fields only.
        let optional = |k: &str, d: &str| {
            let v = s(k, d);
            if v.is_empty() { d.to_owned() } else { v }
        };
        let mode = optional("session_mode", "persistent");
        let label = optional("session_label", "voice");
        let notification = optional("notification", "ready");
        if !matches!(mode.as_str(), "persistent" | "stateless") {
            return Err("Сессии (session_mode): выберите persistent или stateless".into());
        }
        if !name_ok(&label) {
            return Err("Ветка сессии (session_label): 1–32 символа a-z, 0-9, _ или -. Пустое поле = voice".into());
        }
        if !matches!(notification.as_str(), "ready" | "summary" | "off") {
            return Err("Отложенная озвучка (notification): выберите ready, summary или off".into());
        }
        let delivery=optional("notification_delivery","announce");
        if !matches!(delivery.as_str(), "announce"|"dialog"|"say") {
            return Err("Способ уведомления: выберите announce, dialog или say".into());
        }
        let backend_agent=optional("backend_agent",&default_agent);
        if !allowed.contains(&backend_agent) {return Err("Агент бэкенда не разрешён".into());}
        let quiet_hours=if m.get("quiet_hours_enabled").and_then(Value::as_bool).unwrap_or(false) {
            let from=optional("quiet_from","23:00"); let to=optional("quiet_to","08:00");
            if !clock_ok(&from)||!clock_ok(&to){return Err("Тихие часы: используйте ЧЧ:ММ".into());}
            Some((from,to))
        }else{None};
        Ok(Self { url, token, ca_pem, default_agent, allowed, persistent: mode == "persistent", label,
            delivery, deferred:m.get("deferred_results").and_then(Value::as_bool).unwrap_or(true), backend_agent,
            backend_wait_ms:m.get("backend_wait_ms").and_then(Value::as_u64).unwrap_or(15000).min(20000),quiet_hours,
            notification, inline_wait_ms: m.get("inline_wait_ms").and_then(Value::as_u64).unwrap_or(2500).min(5000), observe_minutes: m.get("observe_minutes").and_then(Value::as_u64).unwrap_or(60).clamp(1,1440) })
    }
    pub fn origin(&self) -> &str { self.url.as_str() }
    // Changes to the local UI, routing defaults and voice timing only affect
    // new calls or local delivery. Do not interrupt an authenticated worker.
    pub fn same_task_context(&self, next: &Self) -> bool {
        self.url == next.url && self.token == next.token && self.ca_pem == next.ca_pem
            && self.allowed == next.allowed && self.persistent == next.persistent
            && self.label == next.label
    }
    pub fn permits(&self, agent: &str) -> bool { self.allowed.iter().any(|a| a == agent) }
    pub fn session(&self, agent: &str, device_id: &str, run: &str) -> String {
        if self.persistent {
            format!("agent:{agent}:yajarvis-{}-{}", &device_id[..16], self.label)
        } else {
            format!("agent:{agent}:yajarvis-{}-{run}", &device_id[..16])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn blank_optional_settings_use_defaults() {
        let v = serde_json::json!({"gateway_url":"ws://192.168.1.2:18789","allow_ws":true,
            "api_token":"test","session_mode":"","session_label":"  ","notification":""});
        let cfg=Settings::parse(v.as_object().unwrap()).unwrap();
        assert!(cfg.persistent);
        assert_eq!(cfg.label,"voice");
        assert_eq!(cfg.notification,"ready");
    }
    #[test] fn errors_identify_settings_without_echoing_values() {
        for (field, bad) in [("session_mode","PRIVATE_VALUE"),("session_label","PRIVATE_VALUE"),("notification","PRIVATE_VALUE")] {
            let mut v=serde_json::json!({"gateway_url":"ws://192.168.1.2:18789","allow_ws":true,"api_token":"token-secret"});
            v[field]=Value::String(bad.into());
            let err=Settings::parse(v.as_object().unwrap()).err().unwrap();
            assert!(err.contains(field),"{err}");
            assert!(!err.contains(bad));
            assert!(!err.contains("token-secret"));
        }
    }
    #[test] fn backend_requires_allowed_agent_and_valid_quiet_hours(){
        let mut v=serde_json::json!({"gateway_url":"ws://192.168.1.2:18789","allow_ws":true,"api_token":"test","allowed_agents":"main,codex"});
        let defaults=Settings::parse(v.as_object().unwrap()).unwrap();assert_eq!(defaults.delivery,"announce");assert!(defaults.deferred);assert_eq!(defaults.backend_agent,"main");
        v["backend_agent"]=serde_json::json!("codex");v["backend_wait_ms"]=serde_json::json!(99_000);
        v["quiet_hours_enabled"]=serde_json::json!(true);v["quiet_from"]=serde_json::json!("23:00");v["quiet_to"]=serde_json::json!("08:00");
        let cfg=Settings::parse(v.as_object().unwrap()).unwrap();assert_eq!(cfg.backend_agent,"codex");assert_eq!(cfg.backend_wait_ms,20_000);assert!(cfg.quiet_hours.is_some());
        v["backend_agent"]=serde_json::json!("notallowed");assert!(Settings::parse(v.as_object().unwrap()).is_err());
        v["backend_agent"]=serde_json::json!("");v["quiet_from"]=serde_json::json!("25:00");assert!(Settings::parse(v.as_object().unwrap()).is_err());
    }
    #[test] fn private_only() {
        assert!(parse_url("ws://192.168.1.2:18789", true).is_ok());
        assert!(parse_url("ws://192.168.1.2:18789", false).is_err());
        assert!(parse_url("ws://gateway.home", true).is_err());
        assert!(parse_url("wss://8.8.8.8", true).is_err());
        assert!(parse_url("wss://gateway.home/abc", true).is_err());
        assert!(parse_url("wss://gateway.home:18789", false).is_ok());
    }
}
