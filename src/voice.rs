//! 0.11.9 capabilities. Tickets never leave RAM except in their one host callback.
use serde_json::{Value,json};
use std::{collections::{HashMap,VecDeque},time::Duration};
use tokio::time::Instant;
use sha2::{Digest,Sha256};
use crate::store::{Job,Phase,cap_text};

#[derive(Clone,Copy,Default)]
pub struct Capabilities { pub announce: bool }
impl Capabilities {
    pub fn from_info(info:&Value)->Self { Self{announce:info["dialog_prompt"]==true} }
}

pub struct Ticket { token:String, deadline:Instant, max_bytes:usize, pub epoch:u64 }
impl Ticket {
    pub fn parse(params:&Value, now:Instant, epoch:u64)->Option<Self>{
        let c=params.get("continuation")?;
        let token=c["ticket"].as_str().filter(|s|!s.is_empty()&&s.len()<=256)?;
        let seconds=c["timeout_s"].as_u64().filter(|&n|(2..=120).contains(&n))?;
        let max_bytes=c["max_bytes"].as_u64().filter(|&n|n>=128)?.min(16384) as usize;
        // Classic/subscription also need up to 25 seconds to render the
        // result inside the ticket lifetime. Reserve that time plus one second.
        let margin=if seconds==120{26}else{1};
        Some(Self{token:token.to_owned(),deadline:now+Duration::from_secs(seconds-margin),max_bytes,epoch})
    }
    pub fn expired(&self,now:Instant,epoch:u64)->bool{ self.epoch!=epoch || now>=self.deadline }
    pub fn deadline(&self)->Instant{self.deadline}
    pub fn params(&self,job:&Job)->Value{
        let status=match job.phase {
            Phase::Done=>job.reply.as_deref().filter(|s|!s.trim().is_empty()).unwrap_or("Задача завершилась, но текст ответа не получен."),
            _=>job.detail.as_str(),
        };
        let mut text=format!("OpenClaw, агент {}, задача {}. {}",job.agent,job.id,status);
        if job.reply_truncated || text.len()>self.max_bytes {
            const MARKER:&str="… [сокращено]";
            text.truncate(text.floor_char_boundary(self.max_bytes-MARKER.len()));
            text.push_str(MARKER);
        }
        json!({"ticket":self.token,"result":text})
    }
}

#[derive(PartialEq,Eq)]
pub struct TurnKey { turn:i64, agent:String, message:[u8;32] }
impl TurnKey {
    pub fn new(turn:Option<i64>,agent:&str,message:&str)->Option<Self>{
        Some(Self{turn:turn.filter(|&n|n>0)?,agent:agent.to_owned(),message:Sha256::digest(message.as_bytes()).into()})
    }
}
#[derive(Default)]
pub struct Turns(VecDeque<(TurnKey,String)>);
impl Turns {
    pub fn get(&self,key:&TurnKey)->Option<&str>{self.0.iter().find(|(k,_)|k==key).map(|(_,id)|id.as_str())}
    pub fn insert(&mut self,key:TurnKey,id:String){
        if self.0.len()>=128 {self.0.pop_front();} self.0.push_back((key,id));
    }
}
pub type Tickets=HashMap<String,Ticket>;

// The task is pinned in RAM for the new conversation. Only the user's
// explicit summary setting permits speaking a fragment of the result.
pub fn notice_text(job:&Job,summary:bool)->String{
    match job.phase{
        Phase::Done if summary&&job.reply.is_some()=>format!("OpenClaw, агент {}: {}",job.agent,cap_text(job.reply.as_deref().unwrap_or(""),500)),
        Phase::Done if job.reply.is_none()=>format!("Задача агента {} завершена; текст ответа не получен.",job.agent),
        Phase::Done=>format!("Ответ агента {} готов. Можете попросить меня прочитать результат.",job.agent),
        Phase::Cancelled=>format!("Задача агента {} не была отправлена.",job.agent),
        Phase::Failed=>format!("Задача агента {} завершилась ошибкой.",job.agent),
        _=>format!("Не удалось подтвердить результат задачи агента {}. Она могла продолжить выполнение.",job.agent),
    }
}
pub fn opening_text(job:&Job,summary:bool)->String{
    if summary {
        if let Some(reply)=job.reply.as_deref().map(str::trim).filter(|s|!s.is_empty()){
            // The core limits the opening synthesis to 20 seconds. Keep the
            // complete utterance considerably shorter than a 500-char notice.
            // This is a conservative character limit, not a time guarantee.
            const MAX_CHARS:usize=180;
            const MORE:&str="… Продолжить?";
            let prefix=format!("OpenClaw, агент {}: ",job.agent);
            let budget=MAX_CHARS.saturating_sub(prefix.chars().count());
            let normalized=reply.split_whitespace().collect::<Vec<_>>().join(" ");
            let preview=cap_text(&normalized,budget+1);
            if !job.reply_truncated&&preview.chars().count()<=budget{
                return format!("{prefix}{}",preview.trim_end());
            }
            let excerpt_budget=budget.saturating_sub(MORE.chars().count());
            let excerpt=cap_text(&preview,excerpt_budget);
            let boundary=excerpt.rsplit_once(' ').map(|(before,_)|before)
                .filter(|before|before.chars().count()>=excerpt_budget/2)
                .unwrap_or(&excerpt);
            return format!("{prefix}{}{MORE}",boundary.trim_end());
        }
    }
    format!("Ответ агента OpenClaw {} готов. Хотите узнать результат?",job.agent)
}
