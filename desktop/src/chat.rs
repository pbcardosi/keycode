//! The conversation: what the agent has sent, kept in a shape the window can draw.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    User(String),
    Assistant(String),
    Tool { id: String, name: String, input: String, result: Option<(bool, String)> },
    Notice(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session { pub id: String, pub name: String }

#[derive(Clone, Debug, PartialEq)]
pub struct Permission { pub id: String, pub tool: String, pub reason: String, pub detail: String }

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub header: String,
    pub text: String,
    pub multiple: bool,
    pub options: Vec<(String, String, bool)>,
    pub custom: String,
}

#[derive(Default)]
pub struct Chat {
    pub connected: bool,
    pub items: Vec<Item>,
    pub busy: bool,
    pub provider: String,
    pub model: String,
    pub mode: String,
    pub session: String,
    pub sessions: Vec<Session>,
    pub permission: Option<Permission>,
    pub question: Option<(String, Vec<Question>)>,
    /// What the open folder would switch on, when it isn't trusted yet.
    pub trust: Vec<String>,
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn blocks(content: &Value) -> String {
    list(content).iter().filter_map(|b| b["text"].as_str()).collect()
}

/// The part of a tool's input a person wants to see.
fn summary(input: &Value) -> String {
    ["command", "file_path", "path", "pattern", "url", "query", "description"].iter()
        .find_map(|k| input[k].as_str().map(Into::into))
        .unwrap_or_else(|| if input.is_null() { String::new() } else { input.to_string() })
}

impl Chat {
    pub fn apply(&mut self, m: &Value) {
        match m["type"].as_str().unwrap_or_default() {
            "hello" => {
                self.connected = true;
                self.busy = m["busy"] == true;
                self.set_trust(&m["trust"]);
                self.set_session(m);
            }
            "session" => self.set_session(m),
            "model_changed" => self.set_info(&m["info"]),
            "trust" => self.set_trust(&m["trust"]),
            "busy" => self.busy = m["busy"] == true,
            "sessions" => self.sessions = list(&m["sessions"]).iter()
                .map(|s| Session { id: text(s, "id"), name: text(s, "name") }).collect(),
            "permission" => self.set_permission(&m["permission"]),
            "question" => self.set_question(&m["question"]),
            "event" => self.event(&m["event"]),
            "error" => self.notice(text(m, "message")),
            "stopped" => self.notice("Stopped".into()),
            _ => {}
        }
    }

    pub fn notice(&mut self, message: String) {
        if !message.is_empty() && self.items.last() != Some(&Item::Notice(message.clone())) {
            self.items.push(Item::Notice(message));
        }
    }

    fn event(&mut self, e: &Value) {
        match e["type"].as_str().unwrap_or_default() {
            "text" => {
                let delta = e["delta"].as_str().unwrap_or_default();
                match self.items.last_mut() {
                    Some(Item::Assistant(text)) => text.push_str(delta),
                    _ => self.items.push(Item::Assistant(delta.into())),
                }
            }
            "tool_start" => self.items.push(Item::Tool {
                id: text(e, "id"), name: text(e, "name"), input: summary(&e["input"]), result: None,
            }),
            "tool_result" => self.finish(&text(e, "id"), e["ok"] == true, text(e, "text")),
            _ => {}
        }
    }

    fn finish(&mut self, tool: &str, ok: bool, output: String) {
        for item in self.items.iter_mut().rev() {
            if let Item::Tool { id, result, .. } = item && id == tool {
                *result = Some((ok, output));
                return;
            }
        }
    }

    fn set_info(&mut self, info: &Value) {
        self.provider = text(info, "provider");
        self.model = text(info, "model");
        self.mode = text(info, "permissionMode");
        self.session = text(info, "sessionId");
    }

    fn set_session(&mut self, m: &Value) {
        self.set_info(&m["info"]);
        self.set_permission(&m["permission"]);
        self.set_question(&m["question"]);
        self.items.clear();
        for message in list(&m["history"]) {
            let role = message["role"].as_str().unwrap_or_default();
            for block in list(&message["content"]) {
                match block["type"].as_str().unwrap_or_default() {
                    "text" if role == "user" => self.items.push(Item::User(text(block, "text"))),
                    "text" if role == "assistant" => self.items.push(Item::Assistant(text(block, "text"))),
                    "tool_call" => self.items.push(Item::Tool {
                        id: text(block, "id"), name: text(block, "name"), input: summary(&block["input"]), result: None,
                    }),
                    "tool_result" => self.finish(&text(block, "toolCallId"), block["ok"] == true, blocks(&block["content"])),
                    _ => {}
                }
            }
        }
    }

    fn set_permission(&mut self, p: &Value) {
        self.permission = p.is_object().then(|| Permission {
            id: text(p, "id"), tool: text(p, "tool"), reason: text(p, "reason"),
            detail: p["diff"].as_str().or(p["preview"].as_str()).unwrap_or_default().into(),
        });
    }

    fn set_question(&mut self, q: &Value) {
        self.question = q.is_object().then(|| (text(q, "id"), list(&q["questions"]).iter().map(|q| Question {
            header: text(q, "header"), text: text(q, "question"), multiple: q["multiple"] == true, custom: String::new(),
            options: list(&q["options"]).iter().map(|o| (text(o, "label"), text(o, "description"), false)).collect(),
        }).collect()));
    }

    fn set_trust(&mut self, t: &Value) {
        self.trust = if t["trusted"] == true { vec![] } else {
            list(&t["items"]).iter().map(|i| format!("{}: {}", text(i, "name"), text(i, "detail"))).collect()
        };
    }
}
