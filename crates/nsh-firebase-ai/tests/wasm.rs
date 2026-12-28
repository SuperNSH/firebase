#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

use nsh_firebase_ai::{
    AI, Content, InferenceMode, ModelParams, RequestOptions, get_generative_model,
};
use nsh_firebase_core::{FirebaseOptions, initialize_app};

#[wasm_bindgen_test]
async fn on_device_mode_asks_the_browsers_model() {
    js_sys::eval(
        "globalThis.LanguageModel = { availability: async () => 'available', create: async (options) => ({ \
         prompt: async (text) => options.initialPrompts[0].content + '|' + text, destroy() {} }) }",
    )
    .unwrap();
    let app = initialize_app(FirebaseOptions::demo(), "ai-wasm").unwrap();
    let params = ModelParams {
        model: "gemini-x".to_owned(),
        system_instruction: Some(Content::user("be brief")),
        mode: Some(InferenceMode::OnlyOnDevice),
        ..ModelParams::default()
    };
    let ai = AI::google_ai(&app);
    let model = get_generative_model(&ai, params, RequestOptions::default()).unwrap();
    let response = model
        .generate_content("hi", RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(response.text().unwrap(), "be brief|hi");
}
