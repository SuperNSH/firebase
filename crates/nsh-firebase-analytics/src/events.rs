use nsh_firebase_core::{FirebaseError, error::INVALID_ARGUMENT};
use serde::Serialize;
use serde_json::{Map, Value as JsonValue};

use crate::analytics::FirebaseAnalytics;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Item {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_brand: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_category2: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_category3: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_category4: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_category5: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_list_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_list_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affiliation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coupon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creative_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creative_slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promotion_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promotion_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantity: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discount: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, JsonValue>,
}

impl FirebaseAnalytics {
    async fn log_standard<P: Serialize>(
        &self,
        event: &str,
        params: &P,
    ) -> Result<(), FirebaseError> {
        self.log_event(event, Some(params_of(params)?)).await
    }

    pub async fn log_app_open(&self) -> Result<(), FirebaseError> {
        self.log_event("app_open", None).await
    }

    pub async fn log_tutorial_begin(&self) -> Result<(), FirebaseError> {
        self.log_event("tutorial_begin", None).await
    }

    pub async fn log_tutorial_complete(&self) -> Result<(), FirebaseError> {
        self.log_event("tutorial_complete", None).await
    }

    pub async fn log_in_app_purchase(
        &self,
        params: InAppPurchaseParams,
    ) -> Result<(), FirebaseError> {
        self.log_purchase_in_app(params_of(&params)?).await
    }
}

fn params_of<P: Serialize>(params: &P) -> Result<JsonValue, FirebaseError> {
    let params = serde_json::to_value(params)
        .map_err(|_| FirebaseError::new(INVALID_ARGUMENT, "the event params are not JSON"))?;
    if params.get("currency").is_none()
        && params.get("value").is_some()
        && params.get("virtual_currency_name").is_none()
    {
        return Err(FirebaseError::new(
            INVALID_ARGUMENT,
            "an event with a `value` needs its `currency`",
        ));
    }
    Ok(params)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct InAppPurchaseParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_trial: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_is_discounted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantity: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

macro_rules! standard_events {
    ($(
        $method:ident, $event:literal, $params:ident {
            required {$($required:ident: $required_type:ty),* $(,)?}
            optional {$($optional:ident: $optional_type:ty),* $(,)?}
        }
    )*) => {
        $(
            #[derive(Debug, Clone, Default, PartialEq, Serialize)]
            pub struct $params {
                $(pub $required: $required_type,)*
                $(
                    #[serde(skip_serializing_if = "Option::is_none")]
                    pub $optional: Option<$optional_type>,
                )*
                #[serde(flatten)]
                pub extra: Map<String, JsonValue>,
            }
        )*

        impl FirebaseAnalytics {
            $(
                pub async fn $method(&self, params: $params) -> Result<(), FirebaseError> {
                    self.log_standard($event, &params).await
                }
            )*
        }
    };
}

standard_events! {
    log_add_payment_info, "add_payment_info", AddPaymentInfoParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
            coupon: String,
            payment_type: String,
        }
    }
    log_add_shipping_info, "add_shipping_info", AddShippingInfoParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
            coupon: String,
            shipping_tier: String,
        }
    }
    log_add_to_cart, "add_to_cart", AddToCartParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
        }
    }
    log_add_to_wishlist, "add_to_wishlist", AddToWishlistParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
        }
    }
    log_ad_impression, "ad_impression", AdImpressionParams {
        required {}
        optional {
            ad_platform: String,
            ad_source: String,
            ad_format: String,
            ad_unit_name: String,
            value: f64,
            currency: String,
        }
    }
    log_begin_checkout, "begin_checkout", BeginCheckoutParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
            coupon: String,
        }
    }
    log_campaign_details, "campaign_details", CampaignDetailsParams {
        required {
            source: String,
            medium: String,
            campaign: String,
        }
        optional {
            term: String,
            content: String,
            aclid: String,
            cp1: String,
        }
    }
    log_earn_virtual_currency, "earn_virtual_currency", EarnVirtualCurrencyParams {
        required {
            virtual_currency_name: String,
            value: f64,
        }
        optional {}
    }
    log_generate_lead, "generate_lead", GenerateLeadParams {
        required {}
        optional {
            currency: String,
            value: f64,
        }
    }
    log_join_group, "join_group", JoinGroupParams {
        required {
            group_id: String,
        }
        optional {}
    }
    log_level_end, "level_end", LevelEndParams {
        required {
            level: i64,
        }
        optional {
            success: bool,
        }
    }
    log_level_start, "level_start", LevelStartParams {
        required {
            level: i64,
        }
        optional {}
    }
    log_level_up, "level_up", LevelUpParams {
        required {
            level: i64,
        }
        optional {
            character: String,
        }
    }
    log_login, "login", LoginParams {
        required {
            method: String,
        }
        optional {}
    }
    log_post_score, "post_score", PostScoreParams {
        required {
            score: i64,
        }
        optional {
            level: i64,
            character: String,
        }
    }
    log_purchase, "purchase", PurchaseParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
            coupon: String,
            affiliation: String,
            shipping: f64,
            tax: f64,
            transaction_id: String,
        }
    }
    log_refund, "refund", RefundParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
            coupon: String,
            affiliation: String,
            shipping: f64,
            tax: f64,
            transaction_id: String,
        }
    }
    log_remove_from_cart, "remove_from_cart", RemoveFromCartParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
        }
    }
    log_search, "search", SearchParams {
        required {
            search_term: String,
        }
        optional {
            number_of_nights: i64,
            number_of_rooms: i64,
            number_of_passengers: i64,
            origin: String,
            destination: String,
            start_date: String,
            end_date: String,
            travel_class: String,
        }
    }
    log_select_content, "select_content", SelectContentParams {
        required {
            content_type: String,
            item_id: String,
        }
        optional {}
    }
    log_select_item, "select_item", SelectItemParams {
        required {
            content_type: String,
            item_list_id: String,
            item_list_name: String,
        }
        optional {
            items: Vec<Item>,
        }
    }
    log_select_promotion, "select_promotion", SelectPromotionParams {
        required {
            creative_name: String,
            creative_slot: String,
            location_id: String,
            promotion_id: String,
            promotion_name: String,
        }
        optional {
            items: Vec<Item>,
        }
    }
    log_set_checkout_option, "set_checkout_option", SetCheckoutOptionParams {
        required {}
        optional {
            checkout_step: i64,
            checkout_option: String,
        }
    }
    log_share, "share", ShareParams {
        required {
            content_type: String,
            item_id: String,
            method: String,
        }
        optional {}
    }
    log_sign_up, "sign_up", SignUpParams {
        required {
            method: String,
        }
        optional {}
    }
    log_spend_virtual_currency, "spend_virtual_currency", SpendVirtualCurrencyParams {
        required {
            item_name: String,
            virtual_currency_name: String,
            value: f64,
        }
        optional {}
    }
    log_unlock_achievement, "unlock_achievement", UnlockAchievementParams {
        required {
            achievement_id: String,
        }
        optional {}
    }
    log_view_cart, "view_cart", ViewCartParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
        }
    }
    log_view_item, "view_item", ViewItemParams {
        required {}
        optional {
            items: Vec<Item>,
            currency: String,
            value: f64,
        }
    }
    log_view_item_list, "view_item_list", ViewItemListParams {
        required {}
        optional {
            items: Vec<Item>,
            item_list_id: String,
            item_list_name: String,
        }
    }
    log_view_promotion, "view_promotion", ViewPromotionParams {
        required {}
        optional {
            items: Vec<Item>,
            location_id: String,
            creative_name: String,
            creative_slot: String,
            promotion_id: String,
            promotion_name: String,
        }
    }
    log_view_search_results, "view_search_results", ViewSearchResultsParams {
        required {
            search_term: String,
        }
        optional {}
    }
}
