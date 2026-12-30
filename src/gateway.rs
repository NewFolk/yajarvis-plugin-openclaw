use crate::{config::Settings, store::{now_ms, private_write, cap_text}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, io, net::{IpAddr, SocketAddr}, path::Path, time::Duration};
use tokio::{net::{TcpStream, lookup_host}, time::{Instant, timeout}};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config,
    tungstenite::{Message, protocol::WebSocketConfig}};
use url::Host;
use uuid::Uuid;

const PROTOCOL: u64 = 4;
const QUIET_LIMIT: Duration = Duration::from_secs(60);
const SCOPES: [&str; 2] = ["operator.read", "operator.write"];
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub const DEVICE_TOKEN_FILE: &str = "device-token.json";

#[derive(Clone)]
pub struct Identity { key: SigningKey, pub id: String }
fn hash(data: &[u8]) -> String { format!("{:x}", Sha256::digest(data)) }
impl Identity {
    pub fn load(path: &Path) -> Result<Self, String> {
        let key = match fs::read(path) {
            Ok(raw) => SigningKey::from_bytes(&raw.try_into().map_err(|_| "Повреждён ключ устройства")?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let key = SigningKey::generate(&mut OsRng);
                private_write(path, &key.to_bytes()).map_err(|_| "Не удалось сохранить ключ устройства")?;
                key
            }
            Err(_) => return Err("Не удалось прочитать ключ устройства".into()),
        };
        let id = hash(key.verifying_key().as_bytes());
        Ok(Self { key, id })
    }
    fn device(&self, nonce: &str, signed_at: u64, token: &str) -> Value {
        let payload = format!("v3|{}|cli|cli|operator|{}|{}|{}|{}|linux|",
            self.id, SCOPES.join(","), signed_at, token, nonce);
        json!({"id":self.id, "publicKey":URL_SAFE_NO_PAD.encode(self.key.verifying_key().as_bytes()),
            "signature":URL_SAFE_NO_PAD.encode(self.key.sign(payload.as_bytes()).to_bytes()),
            "signedAt":signed_at,"nonce":nonce})
    }
}
#[derive(Serialize, Deserialize)]
struct StoredToken { origin: String, config_digest: String, device_id: String, token: String }
fn read_token(path: &Path, cfg: &Settings, identity: &Identity) -> Option<String> {
    let v: StoredToken = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (v.origin == cfg.origin() && v.config_digest == hash(cfg.token.as_bytes()) &&
        v.device_id == identity.id && !v.token.is_empty() && !v.token.contains('|')).then_some(v.token)
}
fn save_token(path: &Path, cfg: &Settings, identity: &Identity, token: &str) -> Result<(), String> {
    let v = StoredToken { origin: cfg.origin().to_owned(), config_digest: hash(cfg.token.as_bytes()),
        device_id: identity.id.clone(), token: token.to_owned() };
    private_write(path, &serde_json::to_vec(&v).map_err(|_| "Ошибка сериализации токена")?)
        .map_err(|_| "Не удалось сохранить токен устройства".into())
}
fn private(ip: IpAddr) -> bool {
    match ip { IpAddr::V4(v) => v.is_private(), IpAddr::V6(v) => (v.segments()[0] & 0xfe00) == 0xfc00 }
}
fn io_kind(e:&io::Error)->String {
    e.raw_os_error().map(|n|format!("{:?} (errno {n})", e.kind()))
        .unwrap_or_else(||format!("{:?}", e.kind()))
}
async fn tcp(cfg: &Settings, stage:&mut &'static str) -> Result<TcpStream, String> {
    let host = match cfg.url.host().ok_or("Нет хоста Gateway")? {
        Host::Domain(s) => s.to_owned(), Host::Ipv4(ip) => ip.to_string(), Host::Ipv6(ip) => ip.to_string()
    };
    let port = cfg.url.port_or_known_default().ok_or("Нет порта Gateway")?;
    *stage="DNS";
    crate::diag("DNS", "Проверка IP Gateway");
    let addresses: Vec<SocketAddr> = lookup_host((host.as_str(), port)).await
        .map_err(|e| format!("DNS: не удалось разрешить адрес Gateway ({})",io_kind(&e)))?.collect();
    if addresses.is_empty() || addresses.iter().any(|a| !private(a.ip())) {
        return Err("DNS: Gateway должен разрешаться только в частные IP (RFC1918/ULA)".into());
    }
    crate::diag("DNS", "Частный адрес подтверждён");
    *stage="TCP";
    crate::diag("TCP",&format!("Соединение с портом {port}"));
    let stream = TcpStream::connect(addresses.as_slice()).await
        .map_err(|e| format!("TCP: Gateway недоступен на порту {port} ({})",io_kind(&e)))?;
    let _ = stream.set_nodelay(true);
    crate::diag("TCP","Соединение установлено");
    Ok(stream)
}
fn tls_summary(e:&rustls::Error)->&'static str {
    use rustls::CertificateError as C;
    match e {
        rustls::Error::InvalidCertificate(C::UnknownIssuer)=>"TLS: неизвестный CA (добавьте публичный CA PEM)",
        rustls::Error::InvalidCertificate(C::NotValidForName|C::NotValidForNameContext{..})=>"TLS: имя/IP в URL не совпадает с сертификатом",
        rustls::Error::InvalidCertificate(C::Expired|C::ExpiredContext{..})=>"TLS: сертификат просрочен",
        rustls::Error::InvalidCertificate(C::NotValidYet|C::NotValidYetContext{..})=>"TLS: сертификат ещё не действителен; проверьте время",
        rustls::Error::InvalidCertificate(_)=>"TLS: сертификат отклонён",
        _=>"TLS: ошибка протокола или рукопожатия",
    }
}
fn ws_error(e:&tokio_tungstenite::tungstenite::Error,secure:bool)->String {
    use tokio_tungstenite::tungstenite::{Error as E,error::TlsError};
    match e {
        E::Http(res)=>format!("WebSocket: Gateway/proxy вернул HTTP {} вместо 101",res.status().as_u16()),
        E::Tls(TlsError::Rustls(err))=>tls_summary(err).into(),
        E::Tls(_)=>"TLS: ошибка рукопожатия или имени сервера".into(),
        E::Io(err)=>{
            if let Some(tls)=err.get_ref().and_then(|e|e.downcast_ref::<rustls::Error>()) {
                return tls_summary(tls).into();
            }
            format!("{}: ошибка соединения ({}); проверьте протокол и порт",if secure{"TLS/WS"}else{"WS"},io_kind(err))
        }
        E::Protocol(_)=>"WebSocket: несовместимый ответ; проверьте WS/WSS, порт и прокси".into(),
        _=>"WebSocket: не удалось выполнить upgrade; проверьте WS/WSS и порт".into()
    }
}
#[derive(Debug)]
pub enum RpcError { Transport, Rejected(String), Invalid }
impl RpcError {
    pub fn public(&self) -> String {
        match self { Self::Transport => "Связь с Gateway прервана или истёк сетевой таймаут".into(),
            Self::Rejected(code) => format!("Gateway отклонил RPC ({code})"),
            Self::Invalid => "Некорректный ответ Gateway".into() }
    }
    pub fn disconnected(&self) -> bool { matches!(self, Self::Transport | Self::Invalid) }
}
fn rejection(v: &Value) -> RpcError {
    // Whitelist only known protocol codes. Never expose raw error message/details.
    let code = v["error"]["details"]["code"].as_str().or_else(|| v["error"]["code"].as_str()).unwrap_or("");
    let safe = match code {
        "NOT_PAIRED" | "PAIRING_REQUIRED" | "PAIRING_REJECTED" | "PAIRING_EXPIRED" |
        "DEVICE_IDENTITY_REQUIRED" | "AUTH_TOKEN_MISMATCH" |
        "AUTH_DEVICE_TOKEN_MISMATCH" | "AUTH_TOKEN_MISSING" | "AUTH_UNAUTHORIZED" |
        "AUTH_REQUIRED" | "AUTH_TOKEN_NOT_CONFIGURED" |
        "AUTH_SCOPE_MISMATCH" | "AUTH_RATE_LIMITED" |
        "AUTH_PASSWORD_MISSING" | "AUTH_PASSWORD_MISMATCH" |
        "AUTH_TAILSCALE_IDENTITY_MISSING" | "AUTH_TAILSCALE_PROXY_MISSING" |
        "AUTH_TAILSCALE_WHOIS_FAILED" | "AUTH_TAILSCALE_IDENTITY_MISMATCH" |
        "AUTH_IDENTITY_HEADER_REQUIRED" | "AUTH_VERIFIED_USER_REQUIRED" |
        "CONTROL_UI_ORIGIN_NOT_ALLOWED" | "CONTROL_UI_DEVICE_IDENTITY_REQUIRED" |
        "PROTOCOL_MISMATCH" | "DEVICE_AUTH_INVALID" | "DEVICE_AUTH_DEVICE_ID_MISMATCH" |
        "DEVICE_AUTH_SIGNATURE_EXPIRED" | "DEVICE_AUTH_NONCE_REQUIRED" |
        "DEVICE_AUTH_NONCE_MISMATCH" | "DEVICE_AUTH_SIGNATURE_INVALID" |
        "DEVICE_AUTH_PUBLIC_KEY_INVALID" |
        "INVALID_REQUEST" | "UNAVAILABLE" | "FORBIDDEN" | "UNAUTHORIZED" => code,
        _ => "RPC_REJECTED",
    };
    RpcError::Rejected(safe.to_owned())
}
pub struct Gateway {
    socket: Socket,
    pub version: String,
    pub can_list: bool,
    new_token: Option<String>,
    auth_secret: String,
    last_frame: Instant,
}
impl Gateway {
    async fn frame(&mut self) -> Result<Message, RpcError> {
        let frame=self.socket.next().await.ok_or(RpcError::Transport)?.map_err(|_| RpcError::Transport)?;
        self.last_frame=Instant::now();
        match frame {
            Message::Close(_) => return Err(RpcError::Transport),
            Message::Ping(_) => self.socket.flush().await.map_err(|_| RpcError::Transport)?,
            Message::Text(_) | Message::Pong(_) => (),
            _ => return Err(RpcError::Invalid),
        }
        Ok(frame)
    }
    async fn receive(&mut self) -> Result<Value, RpcError> {
        loop {
            if let Message::Text(s)=self.frame().await? {
                return serde_json::from_str(&s).map_err(|_| RpcError::Invalid);
            }
        }
    }
    fn until_probe(&self) -> Duration {
        QUIET_LIMIT.saturating_sub(self.last_frame.elapsed())
    }
    // Called only between RPCs. Heartbeats/events already prove activity.
    // A silent socket after a Wi-Fi interruption must not consume a command
    // just to discover that the connection is dead.
    pub async fn check_silent_socket(&mut self, wait: Duration) -> Result<(), RpcError> {
        if !self.until_probe().is_zero() { return Ok(()); }
        let nonce=Uuid::new_v4().into_bytes();
        timeout(wait,async {
            self.socket.send(Message::Ping(nonce.to_vec().into())).await.map_err(|_|RpcError::Transport)?;
            loop {
                match self.frame().await? {
                    Message::Pong(data) if data.as_ref()==nonce => return Ok(()),
                    Message::Text(s) => {serde_json::from_str::<Value>(&s).map_err(|_|RpcError::Invalid)?;}
                    _ => (),
                }
            }
        }).await.map_err(|_|RpcError::Transport)?
    }
    pub async fn rpc(&mut self, method: &str, params: Value, wait: Duration) -> Result<Value, RpcError> {
        let id = Uuid::new_v4().to_string();
        let data = json!({"type":"req","id":id,"method":method,"params":params}).to_string();
        timeout(wait, async {
            self.socket.send(Message::Text(data.into())).await.map_err(|_| RpcError::Transport)?;
            loop {
                let v = self.receive().await?;
                if v["type"] == "res" && v["id"].as_str() == Some(id.as_str()) {
                    if v["ok"] == true { return Ok(v["payload"].clone()); }
                    return Err(rejection(&v));
                }
                // Other replies can be the second (terminal) response to agent.
                // All job results are correlated by agent.wait with the run ID.
            }
        }).await.map_err(|_| RpcError::Transport)?
    }
    pub async fn idle(&mut self, wait: Duration) -> Result<(), RpcError> {
        match timeout(wait.min(self.until_probe()), self.receive()).await {
            Err(_) | Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(e),
        }
    }
    pub async fn connect(cfg: &Settings, identity: &Identity, token_path: &Path) -> Result<Self, String> {
        let mut stage="DNS";
        timeout(Duration::from_secs(8), async {
            let stream = tcp(cfg,&mut stage).await?;
            stage=if cfg.url.scheme()=="wss" {"TLS/WebSocket"} else {"WebSocket"};
            crate::diag(stage, "WebSocket upgrade");
            // Connect to the checked address, while TLS verifies the original DNS name.
            // No redirect-following connect_async() and no insecure TLS override.
            let ws_config = WebSocketConfig::default().max_message_size(Some(2 * 1024 * 1024))
                .max_frame_size(Some(2 * 1024 * 1024));
            let connector=if cfg.url.scheme()=="wss" {
                let mut roots=rustls::RootCertStore::empty();
                roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
                if !cfg.ca_pem.is_empty(){
                    let certs=rustls_pemfile::certs(&mut cfg.ca_pem.as_bytes())
                        .collect::<Result<Vec<_>,_>>().map_err(|_|"Неверный CA PEM")?;
                    if certs.is_empty(){return Err("CA PEM не содержит сертификатов".into());}
                    for cert in certs{roots.add(cert).map_err(|_|"Неверный CA сертификат")?;}
                }
                let tls=rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
                    .with_safe_default_protocol_versions().map_err(|_|"Ошибка конфигурации TLS")?
                    .with_root_certificates(roots).with_no_client_auth();
                Some(Connector::Rustls(std::sync::Arc::new(tls)))
            }else{None};
            let (socket, _) = client_async_tls_with_config(cfg.url.as_str(), stream, Some(ws_config), connector)
                .await.map_err(|e|ws_error(&e,cfg.url.scheme()=="wss"))?;
            crate::diag(stage,"WebSocket upgrade 101 OK");
            Self::handshake(socket,cfg,identity,token_path,&mut stage).await
        }).await.map_err(|_| format!("Таймаут подключения: стадия {stage}"))?
    }
    async fn handshake(socket: Socket,cfg:&Settings,identity:&Identity,token_path:&Path,stage:&mut &'static str)->Result<Self,String>{
            *stage="connect.challenge";
            crate::diag(stage,"Ожидание challenge от Gateway");
            let mut gw = Self { socket, version: String::new(), can_list: false, new_token: None,
                auth_secret: String::new(), last_frame: Instant::now() };
            let challenge = gw.receive().await.map_err(|e| format!("connect.challenge: {}",e.public()))?;
            if challenge["type"] != "event" || challenge["event"] != "connect.challenge" {
                return Err("Gateway не прислал connect.challenge".into());
            }
            let nonce = challenge["payload"]["nonce"].as_str().filter(|n| !n.is_empty() && !n.contains('|'))
                .ok_or("Некорректный nonce Gateway")?;
            crate::diag("connect.challenge","Challenge получен");
            *stage="connect/auth";
            let cached = read_token(token_path, cfg, identity);
            crate::diag("connect/auth",if cached.is_some() {"Используется сохранённый device token"}else{"Используется настроенный Gateway token"});
            let token = cached.as_deref().unwrap_or(&cfg.token);
            gw.auth_secret=token.to_owned();
            let auth = if cached.is_some() { json!({"deviceToken":token}) } else { json!({"token":token}) };
            let hello = gw.rpc("connect", json!({
                "minProtocol":PROTOCOL,"maxProtocol":PROTOCOL,
                "client":{"id":"cli","displayName":"YaJarvis OpenClaw","version":env!("CARGO_PKG_VERSION"),"platform":"linux","mode":"cli"},
                "role":"operator","scopes":SCOPES,"caps":[],
                "auth":auth,"device":identity.device(nonce,now_ms(),token)
            }), Duration::from_secs(5)).await.map_err(|e| {
                let public=e.public();
                if matches!(&e,RpcError::Rejected(code) if code=="PAIRING_REQUIRED"||code=="NOT_PAIRED"){
                    format!("connect/auth: {public}. Подтвердите устройство: openclaw devices list / approve")
                }else{format!("connect/auth: {public}")}
            })?;
            if hello["type"] != "hello-ok" || hello["protocol"] != PROTOCOL ||
                hello["auth"]["role"] != "operator" {
                return Err("Gateway не подтвердил operator/protocol 4".into());
            }
            let scopes = hello["auth"]["scopes"].as_array().ok_or("Нет подтверждения scopes")?;
            if !SCOPES.iter().all(|scope| scopes.iter().any(|s| s.as_str()==Some(*scope))) {
                return Err("Gateway не предоставил operator.read и operator.write".into());
            }
            let methods = hello["features"]["methods"].as_array().ok_or("Нет списка RPC")?;
            if !["agent", "agent.wait"].iter().all(|m| methods.iter().any(|x| x.as_str()==Some(*m))) {
                return Err("Gateway не объявляет agent и agent.wait".into());
            }
            gw.can_list = methods.iter().any(|m| m == "agents.list");
            if let Some(new_token) = hello["auth"]["deviceToken"].as_str().filter(|s| !s.is_empty() && Some(*s)!=cached.as_deref()) {
                gw.new_token = Some(new_token.to_owned());
            }
            let version=hello["server"]["version"].as_str().unwrap_or("");
            if !version.is_empty() && version.len()<=64 && !gw.contains_secret(cfg,version)
                && version.bytes().all(|c|c.is_ascii_alphanumeric() || matches!(c,b'.'|b'-'|b'+'|b'_')) {
                gw.version=version.to_owned();
            } else {
                gw.version="не указана".into();
            }
            crate::diag("connect/auth","Gateway подтвердил protocol 4 и scopes");
            Ok(gw)
    }
    // Called only after the supervisor verifies the settings epoch. This prevents
    // an obsolete in-flight handshake from re-creating a reset pairing token.
    pub fn persist_device_token(&self,cfg:&Settings,identity:&Identity,path:&Path)->Result<(),String>{
        if let Some(token)=&self.new_token {save_token(path,cfg,identity,token)?;}
        Ok(())
    }
    // A reconnect may rotate the device token. Both values can be reflected
    // during the same session, including in otherwise harmless metadata.
    fn secrets<'a>(&'a self,cfg:&'a Settings)->[&'a str;3]{
        [cfg.token.as_str(),self.auth_secret.as_str(),self.new_token.as_deref().unwrap_or("")]
    }
    pub fn contains_secret(&self,cfg:&Settings,text:&str)->bool{
        self.secrets(cfg).iter().any(|s|!s.is_empty() && text.contains(*s))
    }
    pub fn clean_reply(&self,cfg:&Settings,mut text:String)->(Option<String>,bool){
        text.retain(|c|!c.is_control() || matches!(c,'\n'|'\t'));
        let mut secrets=self.secrets(cfg);
        secrets.sort_unstable_by_key(|s|std::cmp::Reverse(s.len()));
        for secret in secrets {
            if !secret.is_empty() && text.contains(secret) {text=text.replace(secret,"[redacted]");}
        }
        let truncated=text.chars().nth(8000).is_some();
        if truncated {text=cap_text(&text,8000);}
        ((!text.trim().is_empty()).then_some(text),truncated)
    }
    #[cfg(test)]
    pub(crate) fn simulate_idle(&mut self) {
        self.last_frame=Instant::now()-QUIET_LIMIT;
    }
    #[cfg(test)]
    pub(crate) async fn connect_mock(addr: SocketAddr,cfg:&Settings,id:&Identity,path:&Path)->Result<Self,String>{
        let stream=TcpStream::connect(addr).await.map_err(|_|"mock TCP failed")?;
        let (socket,_)=client_async_tls_with_config(format!("ws://{addr}/"),stream,None,None)
            .await.map_err(|_|"mock WS failed")?;
        let mut stage="connect.challenge";
        Self::handshake(socket,cfg,id,path,&mut stage).await
    }

}

pub enum Observation { Pending, Done(Option<String>, String), Failed(String) }
pub fn observe(id: &str, v: &Value) -> Result<Observation, RpcError> {
    if v["runId"].as_str() != Some(id) { return Err(RpcError::Invalid); }
    match v["status"].as_str() {
        Some("pending") => Ok(Observation::Pending),
        // An ordinary observation timeout is not a task timeout.
        Some("timeout") if v["endedAt"].as_u64().is_none() => Ok(Observation::Pending),
        Some("timeout") => Ok(Observation::Failed("Gateway подтвердил таймаут выполнения".into())),
        Some("error") => Ok(Observation::Failed("Gateway подтвердил ошибку выполнения".into())),
        Some("ok") => {
            let reply = &v["terminalReply"];
            let text = if reply["disposition"] == "visible" {
                reply["text"].as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned)
            } else { None };
            let detail = match reply["disposition"].as_str() {
                Some("silent") => "Завершено без публичного ответа",
                Some("empty") => "Завершено с пустым ответом",
                _ if text.is_none() => "Завершение подтверждено; текст результата не получен",
                _ => "Завершено",
            };
            Ok(Observation::Done(text, detail.into()))
        }
        // Unrecognized statuses must never be treated as confirmation.
        _ => Err(RpcError::Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Verifier, Signature};
    #[tokio::test]
    async fn rotation_redacts_credentials_and_does_not_rewrite_unchanged_token() {
        let dir=tempfile::tempdir().unwrap();
        let identity=Identity::load(&dir.path().join("key")).unwrap();
        let path=dir.path().join(DEVICE_TOKEN_FILE);
        let cfg=Settings::parse(json!({"gateway_url":"wss://gateway.home","api_token":"gateway-token"}).as_object().unwrap()).unwrap();
        save_token(&path,&cfg,&identity,"old-device-token").unwrap();
        let server=mock::start(mock::Mode::Rotate).await;
        let gw=Gateway::connect_mock(server.addr,&cfg,&identity,&path).await.unwrap();
        gw.persist_device_token(&cfg,&identity,&path).unwrap();
        assert_eq!(gw.version,"не указана");
        assert_eq!(read_token(&path,&cfg,&identity).as_deref(),Some("mock-device-token"));
        let (reply,truncated)=gw.clean_reply(&cfg,"gateway-token old-device-token mock-device-token".into());
        assert_eq!(reply.as_deref(),Some("[redacted] [redacted] [redacted]"));
        assert!(!truncated);
        assert_eq!(gw.clean_reply(&cfg,"\u{1} \u{0}".into()),(None,false));
        let (long,cut)=gw.clean_reply(&cfg,"🙂".repeat(8001));
        assert!(cut);
        assert_eq!(long.unwrap().chars().count(),8000);
        drop(gw);
        server.task.await.unwrap();
        let server=mock::start(mock::Mode::Normal).await;
        let gw=Gateway::connect_mock(server.addr,&cfg,&identity,&path).await.unwrap();
        assert!(gw.new_token.is_none());
        assert!(gw.contains_secret(&cfg,"mock-device-token"));
        drop(gw);
        server.task.await.unwrap();
    }

    #[test] fn diagnostic_errors_redact_raw_gateway_messages() {
        let e=rejection(&json!({"error":{"details":{"code":"PAIRING_REQUIRED"},"message":"secret-token"}}));
        assert!(e.public().contains("PAIRING_REQUIRED"));
        assert!(!e.public().contains("secret-token"));
        let e=rejection(&json!({"error":{"details":{"code":"secret-token"}}}));
        assert_eq!(e.public(),"Gateway отклонил RPC (RPC_REJECTED)");
        let tls=rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer);
        let err=tokio_tungstenite::tungstenite::Error::Io(io::Error::new(io::ErrorKind::InvalidData,tls));
        assert!(ws_error(&err,true).contains("неизвестный CA"));
    }
    #[test] fn exact_signed_v3_payload() {
        let key = SigningKey::from_bytes(&[7;32]);
        let id = hash(key.verifying_key().as_bytes());
        let identity = Identity { key, id };
        let obj = identity.device("nonce",123456,"token");
        let s = URL_SAFE_NO_PAD.decode(obj["signature"].as_str().unwrap()).unwrap();
        let sig = Signature::from_slice(&s).unwrap();
        let payload = format!("v3|{}|cli|cli|operator|operator.read,operator.write|123456|token|nonce|linux|",identity.id);
        identity.key.verifying_key().verify(payload.as_bytes(),&sig).unwrap();
    }
    #[test] fn wait_timeout_not_terminal() {
        assert!(matches!(observe("id",&json!({"runId":"id","status":"timeout"})), Ok(Observation::Pending)));
        assert!(matches!(observe("id",&json!({"runId":"id","status":"timeout","endedAt":123})),Ok(Observation::Failed(_))));
        assert!(observe("id",&json!({"runId":"other","status":"ok"})).is_err());
    }
    #[test] fn terminal_reply_only() {
        assert!(matches!(observe("id",&json!({"runId":"id","status":"ok","terminalReply":{"disposition":"visible","text":"done"}})),Ok(Observation::Done(Some(s),_)) if s == "done"));
        assert!(matches!(observe("id",&json!({"runId":"id","status":"ok","terminalReply":{"disposition":"silent"}})),Ok(Observation::Done(None,_))));
        assert!(matches!(observe("id",&json!({"runId":"id","status":"ok"})),Ok(Observation::Done(None,_))));
    }
}

#[cfg(test)]
pub(crate) mod mock {
    use super::*;
    use tokio::{net::TcpListener, task::JoinHandle};
    use tokio_tungstenite::{accept_async, WebSocketStream};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

    #[derive(Clone, Copy)]
    pub enum Mode { Normal, RejectAuth, LostAck, SlowAck, BadJson, Empty, Rotate, Silent }
    pub struct Server {
        pub addr: SocketAddr, pub submits: Arc<AtomicUsize>,
        pub pings: Arc<AtomicUsize>, pub task: JoinHandle<()>
    }
    async fn send(ws:&mut WebSocketStream<TcpStream>,value:Value){
        ws.send(Message::Text(value.to_string().into())).await.unwrap();
    }
    async fn receive(ws:&mut WebSocketStream<TcpStream>,pings:&AtomicUsize)->Option<Value>{
        while let Some(Ok(msg))=ws.next().await {
            if msg.is_ping(){pings.fetch_add(1,Ordering::SeqCst);}
            if let Message::Text(s)=msg{return Some(serde_json::from_str(&s).unwrap());}
        }
        None
    }
    pub async fn start(mode:Mode)->Server {
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr=listener.local_addr().unwrap();
        let submits=Arc::new(AtomicUsize::new(0));
        let count=submits.clone();
        let pings=Arc::new(AtomicUsize::new(0));
        let probe_count=pings.clone();
        let task=tokio::spawn(async move{
            let (stream,_)=listener.accept().await.unwrap();
            let mut ws=accept_async(stream).await.unwrap();
            send(&mut ws,json!({"type":"event","event":"connect.challenge","payload":{"nonce":"test-nonce","ts":now_ms()}})).await;
            let request=receive(&mut ws,&probe_count).await.unwrap();
            assert_eq!(request["method"],"connect");
            assert_eq!(request["params"]["minProtocol"],4);
            assert_eq!(request["params"]["role"],"operator");
            assert_eq!(request["params"]["device"]["nonce"],"test-nonce");
            if matches!(mode,Mode::RejectAuth){
                send(&mut ws,json!({"type":"res","id":request["id"],"ok":false,"error":{"code":"INVALID_REQUEST","details":{"code":"AUTH_TOKEN_MISMATCH"},"message":"secret token should never be exposed"}})).await;
                return;
            }
            let version=if matches!(mode,Mode::Rotate){"old-device-token"}else{"2026.11.12"};
            send(&mut ws,json!({"type":"res","id":request["id"],"ok":true,"payload":{"type":"hello-ok","protocol":4,"auth":{"role":"operator","scopes":SCOPES,"deviceToken":"mock-device-token"},"server":{"version":version},"features":{"methods":["agent","agent.wait","agents.list"],"events":[]}}})).await;
            if matches!(mode,Mode::Silent) {std::future::pending::<()>().await;}
            let mut waited=0;
            while let Some(req)=receive(&mut ws,&probe_count).await {
                let id=&req["id"];let p=&req["params"];
                match req["method"].as_str().unwrap(){
                    "agent"=>{
                        count.fetch_add(1,Ordering::SeqCst);
                        assert_eq!(p["deliver"],false);
                        assert!(p["sessionKey"].as_str().unwrap().starts_with(&format!("agent:{}:",p["agentId"].as_str().unwrap())));
                        if matches!(mode,Mode::LostAck){let _=ws.close(None).await;return;}
                        if matches!(mode,Mode::SlowAck){tokio::time::sleep(Duration::from_millis(500)).await;return;}
                        if matches!(mode,Mode::BadJson){ws.send(Message::Text("not-json".into())).await.unwrap();continue;}
                        send(&mut ws,json!({"type":"res","id":id,"ok":true,"payload":{"runId":p["idempotencyKey"],"status":"accepted"}})).await;
                    }
                    "agent.wait"=>{
                        waited+=1;
                        let payload=if waited==1{json!({"runId":p["runId"],"status":"timeout"})}
                            else if matches!(mode,Mode::Empty){json!({"runId":p["runId"],"status":"ok","terminalReply":{"disposition":"empty"}})}
                            else{json!({"runId":p["runId"],"status":"ok","terminalReply":{"disposition":"visible","text":"mock result"}})};
                        send(&mut ws,json!({"type":"res","id":id,"ok":true,"payload":payload})).await;
                    }
                    "agents.list"=>send(&mut ws,json!({"type":"res","id":id,"ok":true,"payload":{"agents":[{"id":"main"},{"id":"codex"}]}})).await,
                    m=>panic!("unexpected RPC {m}"),
                }
            }
        });
        Server{addr,submits,pings,task}
    }
}
