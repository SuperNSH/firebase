use std::sync::{Arc, Mutex};

use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, FirebaseOptions, RequestHeaderOptions, WireCall,
    call, default_host, host::HostCallFuture, initialize_app, set_default_host, wire_gen as wire,
};
use serde_json::{Value as JsonValue, json};

#[derive(Default)]
struct Module {
    calls: Mutex<Vec<(String, JsonValue)>>,
}

impl FirebaseHost for Module {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        self.calls.lock().unwrap().push((name.to_owned(), args));
        Box::pin(std::future::ready(Ok(json!({ "token": "module" }))))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            platform: "android".to_owned(),
            products: vec!["messaging".to_owned()],
            application_id: Some("dev.nsh.demo".to_owned()),
            signing_sha1: Some("00".to_owned()),
            ..Capabilities::default()
        })
    }
}

#[tokio::test]
async fn a_native_module_is_configured_once_then_answers_its_products() {
    let args = wire::MessagingTokenArgs::default();
    let early = call::<wire::MessagingToken>(&*default_host(), &args).await;
    assert_eq!(early.err().unwrap().code, "core/unavailable");

    let app = initialize_app(FirebaseOptions::demo(), "[DEFAULT]").unwrap();
    let module = Arc::new(Module::default());
    set_default_host(Some(Arc::clone(&module) as Arc<dyn FirebaseHost>));
    for _ in 0..2 {
        let reply = call::<wire::MessagingToken>(&*default_host(), &args).await;
        assert_eq!(reply.ok().unwrap().token, "module");
    }
    let unlisted = call::<wire::CrashlyticsCrash>(&*default_host(), &wire::Empty {}).await;
    assert_eq!(unlisted.err().unwrap().code, "core/unavailable");

    let calls = module.calls.lock().unwrap().clone();
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            wire::CoreConfigure::NAME,
            wire::MessagingToken::NAME,
            wire::MessagingToken::NAME
        ]
    );
    assert_eq!(calls[0].1["options"]["projectId"], "demo-nsh");
    assert!(calls[0].1.get("app").is_none());

    let headers = app
        .request_headers(RequestHeaderOptions::default())
        .await
        .unwrap();
    assert!(headers.contains(&("X-Android-Package".to_owned(), "dev.nsh.demo".to_owned())));
    assert!(headers.contains(&("X-Android-Cert".to_owned(), "00".to_owned())));

    set_default_host(None);
    let late = call::<wire::MessagingToken>(&*default_host(), &args).await;
    assert_eq!(late.err().unwrap().code, "core/unavailable");
}
