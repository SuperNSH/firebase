use nsh_core::{
    element::{SharedString, Signal},
    prelude::*,
};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Route {
    #[default]
    Home,
    Auth,
    Database,
    Storage,
    Messaging,
    Analytics,
    Monitor,
}

pub const PRODUCTS: [Route; 6] = [
    Route::Auth,
    Route::Database,
    Route::Storage,
    Route::Messaging,
    Route::Analytics,
    Route::Monitor,
];

impl Route {
    pub fn key(self) -> SharedString {
        SharedString::from(match self {
            Route::Home => "route:home",
            Route::Auth => "route:auth",
            Route::Database => "route:database",
            Route::Storage => "route:storage",
            Route::Messaging => "route:messaging",
            Route::Analytics => "route:analytics",
            Route::Monitor => "route:monitor",
        })
    }

    pub fn test_id(self) -> &'static str {
        match self {
            Route::Home => "page-home",
            Route::Auth => "page-auth",
            Route::Database => "page-database",
            Route::Storage => "page-storage",
            Route::Messaging => "page-messaging",
            Route::Analytics => "page-analytics",
            Route::Monitor => "page-monitor",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Route::Home => "Firebase demo",
            Route::Auth => "Authentication",
            Route::Database => "Realtime Database",
            Route::Storage => "Cloud Storage",
            Route::Messaging => "Cloud Messaging",
            Route::Analytics => "Analytics",
            Route::Monitor => "Performance",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Route::Home => "",
            Route::Auth => "Email and anonymous sign-in, tokens, users",
            Route::Database => "Reads, writes and live listeners",
            Route::Storage => "Uploads with progress, downloads, metadata",
            Route::Messaging => "Tokens, topics, received messages",
            Route::Analytics => "Events, screen views, user properties",
            Route::Monitor => "Traces and per-call network timings",
        }
    }
}

#[derive(Default, Clone, PartialEq)]
pub struct Routes(pub(crate) Vec<Route>);

pub fn routes() -> Signal<Routes> {
    global::<Routes>()
}

pub fn depth() -> usize {
    routes().with_untracked(|routes| routes.0.len())
}

pub fn push(route: Route) {
    routes().update(|routes| {
        if !routes.0.contains(&route) {
            routes.0.push(route);
        }
    });
}

pub fn pop() {
    routes().update(|routes| {
        routes.0.pop();
    });
}

pub fn truncate(depth: usize) {
    routes().update(|routes| {
        routes.0.truncate(depth);
    });
}
