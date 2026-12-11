use std::cell::RefCell;

use nsh_core::prelude::{Owner, spawn, try_os};
use nsh_firebase_core::logging::{LogLevel, log};

use crate::analytics::FirebaseAnalytics;

type ScreenName<R> = Box<dyn Fn(&R) -> Option<String>>;

pub struct FirebaseAnalyticsObserver<R> {
    analytics: FirebaseAnalytics,
    screen_name: ScreenName<R>,
    shown: RefCell<Option<R>>,
}

impl<R: Clone + PartialEq> FirebaseAnalyticsObserver<R> {
    pub fn new(
        analytics: FirebaseAnalytics,
        screen_name: impl Fn(&R) -> Option<String> + 'static,
    ) -> Self {
        Self {
            analytics,
            screen_name: Box::new(screen_name),
            shown: RefCell::new(None),
        }
    }

    pub fn routes_changed(&self, routes: &[R]) {
        let Some(top) = routes.last() else {
            return;
        };
        let previous = self.shown.replace(Some(top.clone()));
        if previous.as_ref() == Some(top) {
            return;
        }
        let Some(name) = (self.screen_name)(top) else {
            return;
        };
        if try_os().is_none() {
            return;
        }
        let analytics = self.analytics.clone();
        Owner::detached().run(|| {
            spawn(async move {
                if let Err(error) = analytics.log_screen_view(&name, None, None).await {
                    let message = format!("the screen view was not logged: {}", error.code);
                    log(LogLevel::Warn, "analytics", &message);
                }
            })
        });
    }
}
