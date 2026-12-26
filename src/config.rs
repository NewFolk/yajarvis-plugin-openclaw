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
    pub observe_minutes: u64,
    pub inline_wait_ms: u64,
}

pub fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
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
        let mut allowed: Vec<String> = s("allowed_agents", "main")
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter(|s| !s.is_empty()).map(str::to_owned).collect();
        allowed.sort(); allowed.dedup();
        if allowed.len() > 64 || !name_ok(&default_agent) || !allowed.iter().all(|s| name_ok(s))
            || !allowed.contains(&default_agent) {
            return Err("Неверный список агентов или агент по умолчанию не разрешён".into());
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
        Ok(Self { url, token, ca_pem, default_agent, allowed, persistent: mode == "persistent", label,
            notification, inline_wait_ms: m.get("inline_wait_ms").and_then(Value::as_u64).unwrap_or(2500).min(5000), observe_minutes: m.get("observe_minutes").and_then(Value::as_u64).unwrap_or(60).clamp(1,1440) })
    }
    pub fn origin(&self) -> String { self.url.as_str().to_owned() }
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
    #[test] fn private_only() {
        assert!(parse_url("ws://192.168.1.2:18789", true).is_ok());
        assert!(parse_url("ws://192.168.1.2:18789", false).is_err());
        assert!(parse_url("ws://gateway.home", true).is_err());
        assert!(parse_url("wss://8.8.8.8", true).is_err());
        assert!(parse_url("wss://gateway.home/abc", true).is_err());
        assert!(parse_url("wss://gateway.home:18789", false).is_ok());
    }
}
