use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_core::platform::{HttpBody, HttpRequest};
use nsh_testing::{StubHandler, StubReply, StubResponse, StubRoute};
use serde_json::{Value, json};

pub const BUCKET: &str = "demo-nsh.firebasestorage.app";
pub const OLD_SESSION: &str = "http://127.0.0.1:19199/upload/old";

#[derive(Clone)]
pub struct Seen {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn command(&self) -> &str {
        self.header("X-Goog-Upload-Command").unwrap_or("")
    }

    pub fn is_slice(&self) -> bool {
        self.command().starts_with("upload")
    }

    pub fn is_final_slice(&self) -> bool {
        self.command() == "upload, finalize"
    }

    pub fn is_metadata(&self) -> bool {
        self.method == "GET" && !self.url.contains("alt=media")
    }
}

pub struct Session {
    pub name: String,
    pub body: Vec<u8>,
    pub is_final: bool,
}

struct Object {
    body: Vec<u8>,
    metadata: Value,
}

struct Answer {
    matches: Box<dyn Fn(&Seen) -> bool + Send>,
    response: Box<dyn Fn() -> StubResponse + Send>,
    once: bool,
}

#[derive(Default)]
pub struct Server {
    seen: Mutex<Vec<Seen>>,
    objects: Mutex<BTreeMap<String, Object>>,
    sessions: Mutex<BTreeMap<String, Session>>,
    answers: Mutex<Vec<Answer>>,
}

pub fn reply(status: u16, headers: &[(&str, &str)], body: impl Into<Vec<u8>>) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.headers = headers
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    response.body = body.into();
    response
}

pub fn status(status: u16) -> StubResponse {
    reply(status, &[], "")
}

pub fn lost() -> StubResponse {
    let mut response = StubResponse::default();
    response.error = Some("connection reset".to_owned());
    response
}

pub fn late(mut response: StubResponse) -> StubResponse {
    response.delay = Duration::from_secs(1);
    response
}

impl Server {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn routes(self: &Arc<Self>) -> Vec<(String, StubRoute)> {
        ["GET", "POST", "PATCH", "DELETE"]
            .iter()
            .map(|method| {
                let server = Arc::clone(self);
                let handler: StubHandler =
                    Arc::new(move |request: HttpRequest, sink: StubReply| {
                        sink.send(server.answer(request));
                    });
                (
                    format!("{method} http://127.0.0.1:19199/*"),
                    StubRoute::Handler(handler),
                )
            })
            .collect()
    }

    pub fn once(
        &self,
        matches: impl Fn(&Seen) -> bool + Send + 'static,
        response: impl Fn() -> StubResponse + Send + 'static,
    ) {
        self.add(matches, response, true);
    }

    pub fn always(
        &self,
        matches: impl Fn(&Seen) -> bool + Send + 'static,
        response: impl Fn() -> StubResponse + Send + 'static,
    ) {
        self.add(matches, response, false);
    }

    fn add(
        &self,
        matches: impl Fn(&Seen) -> bool + Send + 'static,
        response: impl Fn() -> StubResponse + Send + 'static,
        once: bool,
    ) {
        self.answers.lock().unwrap().push(Answer {
            matches: Box::new(matches),
            response: Box::new(response),
            once,
        });
    }

    pub fn put(&self, name: &str, body: impl Into<Vec<u8>>, metadata: Value) {
        let object = Object {
            body: body.into(),
            metadata,
        };
        self.objects.lock().unwrap().insert(name.to_owned(), object);
    }

    pub fn open_session(&self, url: &str, session: Session) {
        self.sessions
            .lock()
            .unwrap()
            .insert(url.to_owned(), session);
    }

    pub fn object(&self, name: &str) -> Vec<u8> {
        self.objects.lock().unwrap()[name].body.clone()
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    pub fn commands(&self) -> Vec<String> {
        self.seen()
            .iter()
            .map(|seen| seen.command().to_owned())
            .filter(|command| !command.is_empty())
            .collect()
    }

    fn answer(&self, request: HttpRequest) -> StubResponse {
        let seen = Seen {
            method: request.method,
            url: request.url,
            headers: request.headers,
            body: match request.body {
                HttpBody::Bytes(bytes) => bytes,
                _ => Vec::new(),
            },
        };
        self.seen.lock().unwrap().push(seen.clone());
        {
            let mut answers = self.answers.lock().unwrap();
            if let Some(index) = answers.iter().position(|answer| (answer.matches)(&seen)) {
                let response = (answers[index].response)();
                if answers[index].once {
                    answers.remove(index);
                }
                return response;
            }
        }
        match seen.command() {
            "start" => self.start(&seen),
            "" => self.read(&seen),
            command => self.upload(&seen, command),
        }
    }

    fn start(&self, seen: &Seen) -> StubResponse {
        let document: Value = serde_json::from_slice(&seen.body).unwrap();
        let mut sessions = self.sessions.lock().unwrap();
        let url = format!("http://127.0.0.1:19199/upload/{}", sessions.len());
        sessions.insert(
            url.clone(),
            Session {
                name: document["name"].as_str().unwrap().to_owned(),
                body: Vec::new(),
                is_final: false,
            },
        );
        reply(
            200,
            &[
                ("X-Goog-Upload-Status", "active"),
                ("X-Goog-Upload-URL", &url),
            ],
            "",
        )
    }

    fn upload(&self, seen: &Seen, command: &str) -> StubResponse {
        let mut sessions = self.sessions.lock().unwrap();
        let Some(session) = sessions.get_mut(&seen.url) else {
            return status(404);
        };
        if command == "cancel" {
            return status(200);
        }
        let received = session.body.len().to_string();
        if command == "query" {
            let state = if session.is_final { "final" } else { "active" };
            return reply(
                200,
                &[
                    ("X-Goog-Upload-Status", state),
                    ("X-Goog-Upload-Size-Received", &received),
                ],
                "",
            );
        }
        if seen.header("X-Goog-Upload-Offset") != Some(&received) {
            return status(400);
        }
        session.body.extend(&seen.body);
        if !command.contains("finalize") {
            return reply(200, &[("X-Goog-Upload-Status", "active")], "");
        }
        session.is_final = true;
        self.put(&session.name, session.body.clone(), json!({}));
        reply(
            200,
            &[("X-Goog-Upload-Status", "final")],
            self.metadata(&session.name),
        )
    }

    fn metadata(&self, name: &str) -> String {
        let objects = self.objects.lock().unwrap();
        let object = &objects[name];
        let mut document = json!({
            "name": name,
            "bucket": BUCKET,
            "size": object.body.len().to_string(),
        });
        for (key, value) in object.metadata.as_object().unwrap() {
            document[key] = value.clone();
        }
        document.to_string()
    }

    fn read(&self, seen: &Seen) -> StubResponse {
        let (_, bucket) = seen.url.split_once("/v0/b/").unwrap();
        let (_, rest) = bucket.split_once("/o").unwrap();
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        if path.is_empty() {
            return self.list(query);
        }
        let name = path[1..].replace("%2F", "/");
        if !self.objects.lock().unwrap().contains_key(&name) {
            return status(404);
        }
        match seen.method.as_str() {
            "DELETE" => {
                self.objects.lock().unwrap().remove(&name);
                status(204)
            }
            "PATCH" => {
                let change: Value = serde_json::from_slice(&seen.body).unwrap();
                let body = self.object(&name);
                self.put(&name, body, change);
                reply(200, &[], self.metadata(&name))
            }
            _ if query == "alt=media" => self.media(seen, &name),
            _ => reply(200, &[], self.metadata(&name)),
        }
    }

    fn media(&self, seen: &Seen, name: &str) -> StubResponse {
        let body = self.object(name);
        let range = seen
            .header("Range")
            .and_then(|range| range.strip_prefix("bytes="))
            .and_then(|range| range.split_once('-'));
        match range {
            None => reply(200, &[], body),
            Some(_) if body.is_empty() => status(416),
            Some((first, last)) => {
                let first: usize = first.parse().unwrap();
                let last: usize = last.parse().unwrap();
                let end = body.len().min(last + 1);
                reply(206, &[], &body[first..end])
            }
        }
    }

    fn list(&self, query: &str) -> StubResponse {
        let field = |name: &str| {
            query
                .split('&')
                .find_map(|part| part.strip_prefix(name))
                .and_then(|value| value.parse::<usize>().ok())
        };
        let from = field("pageToken=").unwrap_or(0);
        let size = field("maxResults=").unwrap_or(1000).min(2);
        let objects = self.objects.lock().unwrap();
        let items: Vec<Value> = objects
            .keys()
            .skip(from)
            .take(size)
            .map(|name| json!({ "name": name }))
            .collect();
        let mut page = json!({ "items": items, "prefixes": [] });
        if from == 0 {
            page["prefixes"] = json!(["st/inner/"]);
        }
        if from + size < objects.len() {
            page["nextPageToken"] = json!((from + size).to_string());
        }
        reply(200, &[], page.to_string())
    }
}
