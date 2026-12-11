use std::sync::Mutex;

use nsh_core::time;
use nsh_firebase_core::{FirebaseError, lock};

use crate::attributes::invalid;

#[derive(Default)]
enum Stage {
    #[default]
    New,
    Starting,
    Running {
        native_id: Option<String>,
        started_at_ms: i64,
        start: time::Instant,
    },
    Stopped,
}

pub(crate) struct Begun {
    started_at_ms: i64,
    start: time::Instant,
}

pub(crate) struct Ended {
    pub native_id: Option<String>,
    pub started_at_ms: i64,
    pub duration_ms: f64,
}

#[derive(Default)]
pub(crate) struct Run(Mutex<Stage>);

impl Run {
    pub fn begin(&self) -> Option<Begun> {
        let mut stage = lock(&self.0);
        if !matches!(*stage, Stage::New) {
            return None;
        }
        *stage = Stage::Starting;
        Some(Begun {
            started_at_ms: time::unix_ms() as i64,
            start: time::now(),
        })
    }

    pub fn started(
        &self,
        begun: Begun,
        native_id: Result<Option<String>, FirebaseError>,
    ) -> Result<(), FirebaseError> {
        let (stage, result) = match native_id {
            Ok(native_id) => (
                Stage::Running {
                    native_id,
                    started_at_ms: begun.started_at_ms,
                    start: begun.start,
                },
                Ok(()),
            ),
            Err(error) => (Stage::New, Err(error)),
        };
        *lock(&self.0) = stage;
        result
    }

    pub fn end(&self) -> Result<Option<Ended>, FirebaseError> {
        let mut stage = lock(&self.0);
        match std::mem::replace(&mut *stage, Stage::Stopped) {
            Stage::Stopped => Ok(None),
            Stage::Running {
                native_id,
                started_at_ms,
                start,
            } => Ok(Some(Ended {
                native_id,
                started_at_ms,
                duration_ms: time::now().saturating_duration_since(start).as_secs_f64() * 1000.0,
            })),
            before => {
                *stage = before;
                Err(invalid("stop needs a start that succeeded first"))
            }
        }
    }
}
