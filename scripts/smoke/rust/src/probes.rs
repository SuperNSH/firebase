use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_core::{platform::HttpRequest, prelude::*};
use nsh_firebase_ai::{AI, ModelParams, RequestOptions, get_generative_model};
use nsh_firebase_analytics::{Analytics, AnalyticsConfig};
use nsh_firebase_app_check::{AppCheck, AppCheckOptions, NativeAppCheck};
use nsh_firebase_app_distribution::AppDistribution;
use nsh_firebase_auth::Auth;
use nsh_firebase_core::{
    Capabilities, FirebaseApp, FirebaseError, FirebaseHost, PureHost, call, default_host,
    host::HostCallFuture,
    set_default_host,
    wire_gen::{MessagingToken, MessagingTokenArgs},
};
use nsh_firebase_crashlytics::Crashlytics;
use nsh_firebase_data_connect::{
    ConnectorConfig, DataConnectError, DataConnectSettings, EmulatorSettings, get_data_connect,
};
use nsh_firebase_database::{
    Database, EngineReconnect, ListenStatus, Listener, StreamSink, StreamTask, StreamTransport,
};
use nsh_firebase_firestore::Firestore;
use nsh_firebase_functions::Functions;
use nsh_firebase_in_app_messaging::InAppMessaging;
use nsh_firebase_installations::{Installations, MemoryStore};
use nsh_firebase_messaging::Messaging;
use nsh_firebase_perf::Perfmon;
use nsh_firebase_phone_number_verification::PhoneNumberVerification;
use nsh_firebase_remote_config::RemoteConfig;
use nsh_firebase_storage::FirebaseStorage;
use serde_json::{Value, json};

use crate::{Probe, answered};

const STUB: &str = "http://127.0.0.1:18742";
const AI_STUB: &str = "http://127.0.0.1:18743";
const DATA_CONNECT_PORT: u16 = 19399;
const FID: &str = "c0123456789abcdefghijk";

pub fn all(app: &Arc<FirebaseApp>, signed_out: &Arc<FirebaseApp>) -> Vec<(&'static str, Probe)> {
    vec![
        ("ai", Box::pin(ai(Arc::clone(signed_out)))),
        ("analytics", Box::pin(analytics(Arc::clone(app)))),
        ("app-check", Box::pin(app_check(Arc::clone(app)))),
        (
            "app-check.attest",
            Box::pin(app_check_attest(Arc::clone(app))),
        ),
        ("app-check.native", Box::pin(app_check_native())),
        ("app-distribution", Box::pin(app_distribution())),
        ("auth", Box::pin(auth(Arc::clone(app)))),
        ("crashlytics", Box::pin(crashlytics())),
        (
            "data-connect",
            Box::pin(data_connect(Arc::clone(signed_out))),
        ),
        ("database", Box::pin(database(Arc::clone(signed_out)))),
        (
            "database.listen",
            Box::pin(database_listen(Arc::clone(signed_out))),
        ),
        ("firestore", Box::pin(firestore(Arc::clone(app)))),
        ("functions", Box::pin(functions(Arc::clone(app)))),
        ("in-app-messaging", Box::pin(in_app_messaging())),
        ("installations", Box::pin(installations(Arc::clone(app)))),
        ("messaging", Box::pin(messaging())),
        ("perf", Box::pin(perf())),
        (
            "phone-number-verification",
            Box::pin(phone_number_verification()),
        ),
        ("remote-config", Box::pin(remote_config())),
        ("storage", Box::pin(storage(Arc::clone(app)))),
        ("native.late", Box::pin(native_late())),
    ]
}

async fn ai(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let params = ModelParams {
        model: "smoke".to_owned(),
        ..ModelParams::default()
    };
    let options = RequestOptions {
        base_url: Some(AI_STUB.to_owned()),
        ..RequestOptions::default()
    };
    let model = get_generative_model(&AI::google_ai(&app), params, options)?;
    let response = model
        .generate_content("smoke", RequestOptions::default())
        .await?;
    answered(response.text()? == "pong")
}

async fn analytics(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let analytics = Analytics::with_collector(&app, STUB, AnalyticsConfig::default())?;
    analytics.log_event("smoke", None)?;
    analytics.flush().await?;
    answered(analytics.pending() == 0)
}

async fn app_check(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let options = AppCheckOptions {
        base_url: STUB.to_owned(),
        ..AppCheckOptions::debug("smoke")
    };
    let store = Arc::new(nsh_firebase_app_check::MemoryStore::new());
    let token = AppCheck::new(&app, store, options).get_token(true).await?;
    answered(token.token == "smoke-token")
}

async fn app_check_attest(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let store = Arc::new(nsh_firebase_app_check::MemoryStore::new());
    AppCheck::new(&app, store, AppCheckOptions::debug(""))
        .get_token(false)
        .await
        .map(drop)
}

async fn app_check_native() -> Result<(), FirebaseError> {
    NativeAppCheck::new(Arc::new(PureHost))
        .get_token(true)
        .await
        .map(drop)
}

async fn app_distribution() -> Result<(), FirebaseError> {
    AppDistribution.check_for_update().await.map(drop)
}

async fn auth(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let store = Arc::new(nsh_firebase_auth::MemoryStore::new());
    let user = Auth::new(app, store).sign_in_anonymously().await?;
    answered(user.uid == "smoke-user")
}

async fn crashlytics() -> Result<(), FirebaseError> {
    Crashlytics::new(Arc::new(PureHost)).log("smoke").await
}

async fn data_connect(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let config = ConnectorConfig::new("smoke", "smoke", "smoke");
    let connect = get_data_connect(&app, config, DataConnectSettings::default());
    let settings = EmulatorSettings {
        automatic_host_mapping: false,
        ..EmulatorSettings::default()
    };
    connect.use_data_connect_emulator("127.0.0.1", DATA_CONNECT_PORT, settings);
    let failed = |error: DataConnectError| FirebaseError::new(&error.code, error.message);
    let query = connect.execute_query::<Value>("smoke", &()).await;
    let mutation = connect.execute_mutation::<Value>("smoke", &()).await;
    let wanted = json!({ "pong": true });
    answered(query.map_err(failed)?.data == wanted && mutation.map_err(failed)?.data == wanted)
}

async fn database(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let database = Database::from_app(&app, Arc::new(WholeBodyStream))?;
    let value = database.r#ref("smoke").get().await?;
    answered(value == Some(json!({ "ok": true })))
}

#[derive(Default)]
struct Heard {
    dropped: bool,
    value: Option<Value>,
}

async fn database_listen(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let database = Database::from_app(&app, Arc::new(WholeBodyStream))?;
    let heard = Arc::new(Mutex::new(Heard::default()));
    let listener: Listener = {
        let heard = Arc::clone(&heard);
        Arc::new(move |value, status| {
            let mut heard = heard.lock().unwrap();
            match status {
                ListenStatus::Reconnecting { .. } => heard.dropped = true,
                ListenStatus::Live if heard.dropped => heard.value = value.cloned(),
                _ => {}
            }
        })
    };
    let handle = database
        .r#ref("live")
        .listen(Arc::new(EngineReconnect), listener)?;
    let value = loop {
        let value = heard.lock().unwrap().value.clone();
        match value {
            Some(value) => break value,
            None => timer(Duration::from_millis(100)).await,
        }
    };
    handle.off();
    answered(value == json!({ "ok": true }))
}

async fn firestore(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let doc = Firestore::new(&app).get_doc("smoke/doc").await?;
    answered(doc.data == Some(json!({ "ok": true })))
}

async fn functions(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let reply = Functions::new(&app).call("ping", json!({})).await?;
    answered(reply == json!({ "pong": true }))
}

async fn in_app_messaging() -> Result<(), FirebaseError> {
    InAppMessaging.trigger_event("smoke").await
}

async fn installations(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let store = MemoryStore::seeded([(
        format!("nsh.firebase.installations.{}", app.name),
        json!({ "v": 1, "fid": FID, "refreshToken": "smoke" }).to_string(),
    )]);
    let client = Installations::new(app, Arc::new(store), Arc::new(PureHost));
    answered(client.get_id().await? == FID)
}

async fn messaging() -> Result<(), FirebaseError> {
    Messaging::new(Arc::new(PureHost)).token().await.map(drop)
}

async fn perf() -> Result<(), FirebaseError> {
    let trace = Perfmon::new(Arc::new(PureHost), None)
        .start_trace("smoke")
        .await?;
    answered(trace.stop().await?.name == "smoke")
}

async fn phone_number_verification() -> Result<(), FirebaseError> {
    PhoneNumberVerification.verified_number().await.map(drop)
}

async fn remote_config() -> Result<(), FirebaseError> {
    let config = RemoteConfig::new();
    config.set_defaults(&json!({ "greeting": "hello" }))?;
    answered(config.get_string("greeting") == "hello")
}

async fn storage(app: Arc<FirebaseApp>) -> Result<(), FirebaseError> {
    let metadata = FirebaseStorage::new(&app)?
        .r#ref("smoke.bin")
        .get_metadata()
        .await?;
    answered(metadata.name == "smoke.bin")
}

async fn native_late() -> Result<(), FirebaseError> {
    set_default_host(Some(Arc::new(LateHost)));
    let reply = call::<MessagingToken>(&*default_host(), &MessagingTokenArgs::default()).await?;
    answered(reply.token == "late")
}

struct LateHost;

impl FirebaseHost for LateHost {
    fn call(&self, _name: &str, _args: Value) -> HostCallFuture {
        Box::pin(async { Ok(json!({ "configured": true, "token": "late" })) })
    }

    fn post(&self, _name: &str, _args: Value) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            protocol: 2,
            products: vec!["messaging".to_owned()],
            ..Capabilities::default()
        })
    }
}

struct WholeBodyStream;

impl StreamTransport for WholeBodyStream {
    fn open(&self, request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
        spawn(async move {
            match fetch(request).await {
                Ok(response) => {
                    sink.head(response.status());
                    sink.data(response.text().into_bytes());
                    sink.end();
                }
                Err(error) => sink.failed(error),
            }
        });
        Box::new(NoTask)
    }
}

struct NoTask;

impl StreamTask for NoTask {
    fn cancel(self: Box<Self>) {}
}
