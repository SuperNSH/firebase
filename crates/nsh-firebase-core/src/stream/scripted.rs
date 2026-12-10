use std::{collections::VecDeque, sync::Mutex};

use super::{Connection, ConnectionDriver, StreamRequest, StreamTransport};
use crate::sync::lock;

pub struct Opened {
    pub request: StreamRequest,
    pub is_socket: bool,
    pub driver: ConnectionDriver,
}

#[derive(Default)]
pub struct ScriptedTransport(Mutex<VecDeque<Opened>>);

impl ScriptedTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take(&self) -> Option<Opened> {
        lock(&self.0).pop_front()
    }

    fn open(&self, request: StreamRequest, is_socket: bool) -> Connection {
        let (connection, driver) = Connection::pair();
        lock(&self.0).push_back(Opened {
            request,
            is_socket,
            driver,
        });
        connection
    }
}

impl StreamTransport for ScriptedTransport {
    fn http(&self, request: StreamRequest) -> Connection {
        self.open(request, false)
    }

    fn socket(&self, request: StreamRequest) -> Connection {
        self.open(request, true)
    }
}
