use std::{future::Future, pin::Pin};

use crate::bridge::Reply;

pub(crate) const SESSION: bool = cfg!(nshfb_session);
pub(crate) const SECURE: bool = cfg!(nshfb_secure);

type Work = Pin<Box<dyn Future<Output = Reply>>>;

#[cfg_attr(not(any(nshfb_session, nshfb_secure)), allow(unused_variables))]
pub(crate) fn call(name: &str, json: &str) -> Option<Work> {
    #[cfg(nshfb_session)]
    match name {
        "firebase.auth.openSession" => {
            return Some(in_engine(crate::session::open(json.to_owned())));
        }
        "firebase.auth.closeSession" => return Some(in_engine(crate::session::close())),
        "firebase.auth.providerSignIn" => {
            return Some(in_engine(crate::provider::sign_in(json.to_owned())));
        }
        _ => {}
    }
    #[cfg(nshfb_secure)]
    if name.starts_with("firebase.auth.secure") {
        let work = crate::secure::answer(name.to_owned(), json.to_owned());
        return Some(in_engine(work));
    }
    None
}

#[cfg(any(nshfb_session, nshfb_secure))]
fn in_engine(work: impl Future<Output = Reply> + 'static) -> Work {
    if nsh_core::prelude::try_os().is_none() {
        let error = crate::bridge::NativeError::unavailable();
        return Box::pin(std::future::ready(Err(error)));
    }
    Box::pin(work)
}
