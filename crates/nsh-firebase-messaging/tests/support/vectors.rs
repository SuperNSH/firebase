use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use nsh_firebase_core::{Capabilities, FirebaseError, FirebaseHost, host::HostCallFuture, lock};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Fake {
    product: &'static str,
    calls: Mutex<Vec<(String, Value)>>,
    covered: Mutex<BTreeSet<String>>,
    failing: AtomicBool,
    reply: usize,
}

pub fn folder(product: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/vectors")
        .join(product)
}

pub fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

pub fn vector(name: &str) -> Value {
    let mut parts = name.split('.').skip(1);
    let (product, method) = (parts.next().unwrap(), parts.next().unwrap());
    read(&folder(product).join(format!("{method}.json")))
}

impl Fake {
    pub fn new(product: &'static str, reply: usize) -> Arc<Self> {
        Arc::new(Self {
            product,
            reply,
            ..Self::default()
        })
    }

    pub fn calls(&self) -> Vec<(String, Value)> {
        lock(&self.calls).clone()
    }

    pub fn fail(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    pub fn check<T>(&self, name: &str, args: &Value, ok: Result<T, FirebaseError>) {
        ok.unwrap_or_else(|error| panic!("{name}: {error}"));
        let last = self.calls().pop().unwrap();
        assert_eq!(last, (name.to_owned(), args.clone()));
        lock(&self.covered).insert(name.to_owned());
    }

    pub fn check_error<T>(&self, name: &str, result: Result<T, FirebaseError>) {
        let code = result.err().map(|error| error.code);
        assert_eq!(code.as_deref(), vector(name)["errors"][0]["code"].as_str());
    }

    pub fn missing(&self) -> Vec<String> {
        let covered = lock(&self.covered);
        fs::read_dir(folder(self.product))
            .unwrap()
            .map(|file| read(&file.unwrap().path()))
            .filter(|vector| vector.get("args").is_some())
            .map(|vector| vector["name"].as_str().unwrap().to_owned())
            .filter(|name| !covered.contains(name))
            .collect()
    }
}

impl FirebaseHost for Fake {
    fn call(&self, name: &str, args: Value) -> HostCallFuture {
        lock(&self.calls).push((name.to_owned(), args));
        let vector = vector(name);
        let answer = if self.failing.load(Ordering::SeqCst) {
            Err(FirebaseError::from_host_code(
                "ERR_NSH_HOST_ERROR",
                format!("nshfb2:{}", vector["errors"][0]),
            ))
        } else {
            Ok(vector["replies"][self.reply].clone())
        };
        Box::pin(std::future::ready(answer))
    }

    fn post(&self, _name: &str, _args: Value) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        serde_json::from_value(json!({
            "protocol": 2,
            "platform": "ios",
            "sdkVersion": "0",
            "products": [self.product],
            "features": [],
            "configured": true,
        }))
        .ok()
    }
}

macro_rules! check_call {
    ($fake:expr, $name:literal, $args:expr, $call:expr) => {{
        $fake.fail(false);
        $fake.check($name, &$args, $call.await);
        $fake.fail(true);
        $fake.check_error($name, $call.await);
        $fake.fail(false);
    }};
    ($fake:expr, $name:literal, $call:expr) => {
        check_call!($fake, $name, vectors::vector($name)["args"][0], $call)
    };
}
pub(crate) use check_call;
