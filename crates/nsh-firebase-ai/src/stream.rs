use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use tokio::sync::Mutex;

use crate::{
    error::AIError,
    response::GenerateContentResponse,
    transport::{Messages, read_message},
};

pub(crate) fn read_response(
    is_google_ai: bool,
    message: serde_json::Value,
) -> Result<GenerateContentResponse, AIError> {
    let response: GenerateContentResponse = read_message(message)?;
    if is_google_ai {
        response.map_google_ai()
    } else {
        Ok(response)
    }
}

type Whole = Result<GenerateContentResponse, AIError>;

struct Collector {
    messages: Option<Messages>,
    is_google_ai: bool,
    responses: Vec<GenerateContentResponse>,
    read: usize,
    told_error: bool,
    whole: Rc<RefCell<Option<Whole>>>,
}

impl Collector {
    async fn collect_one(&mut self) {
        let Some(messages) = &mut self.messages else {
            return;
        };
        let message = messages.next().await;
        let response = message.and_then(|message| {
            message
                .map(|message| read_response(self.is_google_ai, message))
                .transpose()
        });
        match response {
            Ok(Some(response)) => self.responses.push(response),
            Ok(None) => self.finish(GenerateContentResponse::aggregate(&self.responses)),
            Err(error) => self.finish(Err(error)),
        }
    }

    fn finish(&mut self, whole: Whole) {
        self.messages = None;
        self.whole.replace(Some(whole));
    }

    async fn next(&mut self) -> Option<Whole> {
        loop {
            while let Some(response) = self.responses.get(self.read) {
                self.read += 1;
                if response.is_worth_yielding() {
                    return Some(Ok(response.clone()));
                }
            }
            let whole = self.whole.borrow().clone();
            match whole {
                None => self.collect_one().await,
                Some(Err(error)) if !self.told_error => {
                    self.told_error = true;
                    return Some(Err(error));
                }
                Some(_) => return None,
            }
        }
    }

    async fn response(&mut self) -> Whole {
        loop {
            let whole = self.whole.borrow().clone();
            match whole {
                Some(whole) => return whole,
                None => self.collect_one().await,
            }
        }
    }
}

pub struct GenerateContentStreamResult(Rc<Mutex<Collector>>);

impl GenerateContentStreamResult {
    pub(crate) fn new(is_google_ai: bool, messages: Messages) -> Self {
        Self(Rc::new(Mutex::new(Collector {
            messages: Some(messages),
            is_google_ai,
            responses: Vec::new(),
            read: 0,
            told_error: false,
            whole: Rc::default(),
        })))
    }

    pub(crate) fn whole(response: GenerateContentResponse) -> Self {
        Self(Rc::new(Mutex::new(Collector {
            messages: None,
            is_google_ai: false,
            responses: vec![response.clone()],
            read: 0,
            told_error: false,
            whole: Rc::new(RefCell::new(Some(Ok(response)))),
        })))
    }

    pub async fn next(&self) -> Option<Result<GenerateContentResponse, AIError>> {
        self.0.lock().await.next().await
    }

    pub async fn response(&self) -> Result<GenerateContentResponse, AIError> {
        self.0.lock().await.response().await
    }

    pub(crate) async fn watch(&self) -> StreamWatch {
        StreamWatch {
            collector: Rc::downgrade(&self.0),
            whole: Rc::clone(&self.0.lock().await.whole),
        }
    }
}

pub(crate) struct StreamWatch {
    collector: Weak<Mutex<Collector>>,
    whole: Rc<RefCell<Option<Whole>>>,
}

impl StreamWatch {
    pub async fn settle(&self) -> Option<Whole> {
        if let Some(collector) = self.collector.upgrade() {
            return Some(collector.lock().await.response().await);
        }
        self.whole.borrow().clone()
    }
}
