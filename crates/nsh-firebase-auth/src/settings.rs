use std::{collections::HashMap, fmt, sync::Mutex};

use nsh_firebase_core::lock;

#[derive(Default)]
pub struct AuthSettings {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    verification_disabled: bool,
    force_recaptcha: bool,
    sms_codes: HashMap<String, String>,
}

impl fmt::Debug for AuthSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthSettings").finish_non_exhaustive()
    }
}

impl AuthSettings {
    pub fn app_verification_disabled_for_testing(&self) -> bool {
        lock(&self.state).verification_disabled
    }

    pub fn set_app_verification_disabled_for_testing(&self, disabled: bool) {
        lock(&self.state).verification_disabled = disabled;
    }

    pub fn force_recaptcha_flow_for_testing(&self) -> bool {
        lock(&self.state).force_recaptcha
    }

    pub fn set_force_recaptcha_flow_for_testing(&self, force: bool) {
        lock(&self.state).force_recaptcha = force;
    }

    pub fn set_auto_retrieved_sms_code_for_phone_number(&self, phone_number: &str, code: &str) {
        lock(&self.state)
            .sms_codes
            .insert(phone_number.to_owned(), code.to_owned());
    }

    pub(crate) fn auto_retrieved_sms_code(&self, phone_number: &str) -> Option<String> {
        lock(&self.state).sms_codes.get(phone_number).cloned()
    }
}
