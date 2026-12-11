use std::sync::Arc;

use nsh_firebase_analytics::*;
use nsh_firebase_core::{FirebaseOptions, initialize_app};
use serde_json::{Value as JsonValue, json};

fn items() -> Vec<Item> {
    vec![Item {
        item_id: Some("sku-1".to_owned()),
        quantity: Some(2),
        price: Some(9.5),
        ..Item::default()
    }]
}

fn recording(name: &str) -> (FirebaseAnalytics, Arc<InMemoryTransport>) {
    let app = initialize_app(FirebaseOptions::demo(), name).unwrap();
    let (client, transport) = Analytics::recording(
        &app,
        Arc::new(ManualClock::new(1_000_000)),
        Arc::new(MemoryStorage::new()),
        AnalyticsConfig::default(),
    )
    .unwrap();
    let analytics = initialize_analytics(client.clone());
    let again = get_analytics(&app);
    drop(analytics);
    CLIENT.with(|slot| slot.replace(Some(client)));
    (again, transport)
}

thread_local! {
    static CLIENT: std::cell::RefCell<Option<Analytics>> = const { std::cell::RefCell::new(None) };
}

async fn sent(transport: &InMemoryTransport) -> AnalyticsEvent {
    let client = CLIENT.with(|slot| slot.borrow().clone()).unwrap();
    client.flush().await.unwrap();
    let event = transport.batches()[0].events[0].clone();
    transport.clear();
    event
}

macro_rules! logged {
    ($analytics:ident, $transport:ident, $name:literal, $method:ident($params:expr)) => {
        $analytics.$method($params).await.unwrap();
        let event = sent(&$transport).await;
        assert_eq!(event.name, expected()[$name]["event"], "{}", $name);
        assert_eq!(event.params, expected()[$name]["params"], "{}", $name);
    };
}

fn expected() -> JsonValue {
    serde_json::from_str(include_str!(
        "../../../examples/tsx-app/tests/analytics-events.json"
    ))
    .unwrap()
}

#[tokio::test]
async fn every_standard_event_carries_its_parameters() {
    let (analytics, transport) = recording("standard-events");
    logged!(
        analytics,
        transport,
        "logAddPaymentInfo",
        log_add_payment_info(AddPaymentInfoParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            coupon: Some("coupon".to_owned()),
            payment_type: Some("payment_type".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logAddShippingInfo",
        log_add_shipping_info(AddShippingInfoParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            coupon: Some("coupon".to_owned()),
            shipping_tier: Some("shipping_tier".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logAddToCart",
        log_add_to_cart(AddToCartParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logAddToWishlist",
        log_add_to_wishlist(AddToWishlistParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logAdImpression",
        log_ad_impression(AdImpressionParams {
            ad_platform: Some("ad_platform".to_owned()),
            ad_source: Some("ad_source".to_owned()),
            ad_format: Some("ad_format".to_owned()),
            ad_unit_name: Some("ad_unit_name".to_owned()),
            value: Some(1.5),
            currency: Some("currency".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logBeginCheckout",
        log_begin_checkout(BeginCheckoutParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            coupon: Some("coupon".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logCampaignDetails",
        log_campaign_details(CampaignDetailsParams {
            source: "source".to_owned(),
            medium: "medium".to_owned(),
            campaign: "campaign".to_owned(),
            term: Some("term".to_owned()),
            content: Some("content".to_owned()),
            aclid: Some("aclid".to_owned()),
            cp1: Some("cp1".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logEarnVirtualCurrency",
        log_earn_virtual_currency(EarnVirtualCurrencyParams {
            virtual_currency_name: "virtual_currency_name".to_owned(),
            value: 1.5,

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logGenerateLead",
        log_generate_lead(GenerateLeadParams {
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logJoinGroup",
        log_join_group(JoinGroupParams {
            group_id: "group_id".to_owned(),

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logLevelEnd",
        log_level_end(LevelEndParams {
            level: 3,
            success: Some(true),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logLevelStart",
        log_level_start(LevelStartParams {
            level: 3,

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logLevelUp",
        log_level_up(LevelUpParams {
            level: 3,
            character: Some("character".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logLogin",
        log_login(LoginParams {
            method: "method".to_owned(),

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logPostScore",
        log_post_score(PostScoreParams {
            score: 3,
            level: Some(3),
            character: Some("character".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logPurchase",
        log_purchase(PurchaseParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            coupon: Some("coupon".to_owned()),
            affiliation: Some("affiliation".to_owned()),
            shipping: Some(1.5),
            tax: Some(1.5),
            transaction_id: Some("transaction_id".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logRefund",
        log_refund(RefundParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            coupon: Some("coupon".to_owned()),
            affiliation: Some("affiliation".to_owned()),
            shipping: Some(1.5),
            tax: Some(1.5),
            transaction_id: Some("transaction_id".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logRemoveFromCart",
        log_remove_from_cart(RemoveFromCartParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logSearch",
        log_search(SearchParams {
            search_term: "search_term".to_owned(),
            number_of_nights: Some(3),
            number_of_rooms: Some(3),
            number_of_passengers: Some(3),
            origin: Some("origin".to_owned()),
            destination: Some("destination".to_owned()),
            start_date: Some("start_date".to_owned()),
            end_date: Some("end_date".to_owned()),
            travel_class: Some("travel_class".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logSelectContent",
        log_select_content(SelectContentParams {
            content_type: "content_type".to_owned(),
            item_id: "item_id".to_owned(),

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logSelectItem",
        log_select_item(SelectItemParams {
            content_type: "content_type".to_owned(),
            item_list_id: "item_list_id".to_owned(),
            item_list_name: "item_list_name".to_owned(),
            items: Some(items()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logSelectPromotion",
        log_select_promotion(SelectPromotionParams {
            creative_name: "creative_name".to_owned(),
            creative_slot: "creative_slot".to_owned(),
            location_id: "location_id".to_owned(),
            promotion_id: "promotion_id".to_owned(),
            promotion_name: "promotion_name".to_owned(),
            items: Some(items()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logSetCheckoutOption",
        log_set_checkout_option(SetCheckoutOptionParams {
            checkout_step: Some(3),
            checkout_option: Some("checkout_option".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logShare",
        log_share(ShareParams {
            content_type: "content_type".to_owned(),
            item_id: "item_id".to_owned(),
            method: "method".to_owned(),

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logSignUp",
        log_sign_up(SignUpParams {
            method: "method".to_owned(),

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logSpendVirtualCurrency",
        log_spend_virtual_currency(SpendVirtualCurrencyParams {
            item_name: "item_name".to_owned(),
            virtual_currency_name: "virtual_currency_name".to_owned(),
            value: 1.5,

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logUnlockAchievement",
        log_unlock_achievement(UnlockAchievementParams {
            achievement_id: "achievement_id".to_owned(),

            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logViewCart",
        log_view_cart(ViewCartParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logViewItem",
        log_view_item(ViewItemParams {
            items: Some(items()),
            currency: Some("currency".to_owned()),
            value: Some(1.5),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logViewItemList",
        log_view_item_list(ViewItemListParams {
            items: Some(items()),
            item_list_id: Some("item_list_id".to_owned()),
            item_list_name: Some("item_list_name".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logViewPromotion",
        log_view_promotion(ViewPromotionParams {
            items: Some(items()),
            location_id: Some("location_id".to_owned()),
            creative_name: Some("creative_name".to_owned()),
            creative_slot: Some("creative_slot".to_owned()),
            promotion_id: Some("promotion_id".to_owned()),
            promotion_name: Some("promotion_name".to_owned()),
            ..Default::default()
        })
    );
    logged!(
        analytics,
        transport,
        "logViewSearchResults",
        log_view_search_results(ViewSearchResultsParams {
            search_term: "search_term".to_owned(),

            ..Default::default()
        })
    );

    analytics.log_app_open().await.unwrap();
    assert_eq!(sent(&transport).await.name, "app_open");
    analytics.log_tutorial_begin().await.unwrap();
    assert_eq!(sent(&transport).await.name, "tutorial_begin");
    analytics.log_tutorial_complete().await.unwrap();
    assert_eq!(sent(&transport).await.name, "tutorial_complete");
}

#[tokio::test]
async fn a_value_without_its_currency_is_refused() {
    let (analytics, transport) = recording("event-currency");
    let error = analytics
        .log_purchase(PurchaseParams {
            value: Some(1.5),
            ..PurchaseParams::default()
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, "core/invalid-argument");
    assert!(transport.batches().is_empty());
}

#[tokio::test]
async fn an_event_takes_the_apps_own_parameters_too() {
    let (analytics, transport) = recording("event-extra");
    let extra = json!({ "promo": "spring" });
    analytics
        .log_view_cart(ViewCartParams {
            extra: extra.as_object().unwrap().clone(),
            ..ViewCartParams::default()
        })
        .await
        .unwrap();
    assert_eq!(sent(&transport).await.params, extra);
}
