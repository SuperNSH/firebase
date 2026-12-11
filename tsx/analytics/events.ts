import { platform } from "nsh";
import { CODES, FirebaseError } from "../core/error";
import { type Analytics, NativeAnalytics, unavailable } from "./native";
import type { EventParams } from "./types";

export interface AnalyticsItem {
  item_id?: string;
  item_name?: string;
  item_brand?: string;
  item_variant?: string;
  item_category?: string;
  item_category2?: string;
  item_category3?: string;
  item_category4?: string;
  item_category5?: string;
  item_list_id?: string;
  item_list_name?: string;
  location_id?: string;
  affiliation?: string;
  coupon?: string;
  creative_name?: string;
  creative_slot?: string;
  promotion_id?: string;
  promotion_name?: string;
  quantity?: number;
  index?: number;
  price?: number;
  discount?: number;
  [key: string]: string | number | boolean | undefined;
}

function withoutUndefined(values: EventParams): EventParams {
  return Object.fromEntries(Object.entries(values).filter(([, value]) => value !== undefined));
}

function paramsOf(event: string, given: EventParams, required: string[]): EventParams {
  const params = withoutUndefined(given);
  const missing = required.filter((name) => !(name in params));
  if (missing.length > 0) {
    throw new FirebaseError(CODES.invalidArgument, `the event ${event} needs ${missing.join(", ")}`);
  }
  if ("value" in params && !("currency" in params) && !("virtual_currency_name" in params)) {
    throw new FirebaseError(CODES.invalidArgument, "an event with a `value` needs its `currency`");
  }
  if (Array.isArray(params.items)) params.items = (params.items as EventParams[]).map(withoutUndefined);
  return params;
}

function logStandardEvent(
  analytics: Analytics,
  event: string,
  params: EventParams,
  required: string[] = [],
): Promise<void> {
  return analytics.logEvent(event, paramsOf(event, params, required));
}

export function logAppOpen(analytics: Analytics): Promise<void> {
  return analytics.logEvent("app_open");
}

export function logTutorialBegin(analytics: Analytics): Promise<void> {
  return analytics.logEvent("tutorial_begin");
}

export function logTutorialComplete(analytics: Analytics): Promise<void> {
  return analytics.logEvent("tutorial_complete");
}

export interface InAppPurchaseParams extends EventParams {
  currency?: string;
  free_trial?: boolean;
  price?: number;
  price_is_discounted?: boolean;
  product_id?: string;
  product_name?: string;
  quantity?: number;
  subscription?: boolean;
  value?: number;
}

export function logInAppPurchase(_analytics: Analytics, params: InAppPurchaseParams = {}): Promise<void> {
  if (platform.os !== "ios") return unavailable("in_app_purchase needs the Firebase SDK on iOS");
  return new NativeAnalytics().logReservedEvent("in_app_purchase", paramsOf("in_app_purchase", params, []));
}

export interface AddPaymentInfoParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
  coupon?: string;
  payment_type?: string;
}

export function logAddPaymentInfo(analytics: Analytics, params: AddPaymentInfoParams = {}): Promise<void> {
  return logStandardEvent(analytics, "add_payment_info", params);
}

export interface AddShippingInfoParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
  coupon?: string;
  shipping_tier?: string;
}

export function logAddShippingInfo(analytics: Analytics, params: AddShippingInfoParams = {}): Promise<void> {
  return logStandardEvent(analytics, "add_shipping_info", params);
}

export interface AddToCartParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
}

export function logAddToCart(analytics: Analytics, params: AddToCartParams = {}): Promise<void> {
  return logStandardEvent(analytics, "add_to_cart", params);
}

export interface AddToWishlistParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
}

export function logAddToWishlist(analytics: Analytics, params: AddToWishlistParams = {}): Promise<void> {
  return logStandardEvent(analytics, "add_to_wishlist", params);
}

export interface AdImpressionParams extends EventParams {
  ad_platform?: string;
  ad_source?: string;
  ad_format?: string;
  ad_unit_name?: string;
  value?: number;
  currency?: string;
}

export function logAdImpression(analytics: Analytics, params: AdImpressionParams = {}): Promise<void> {
  return logStandardEvent(analytics, "ad_impression", params);
}

export interface BeginCheckoutParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
  coupon?: string;
}

export function logBeginCheckout(analytics: Analytics, params: BeginCheckoutParams = {}): Promise<void> {
  return logStandardEvent(analytics, "begin_checkout", params);
}

export interface CampaignDetailsParams extends EventParams {
  source: string;
  medium: string;
  campaign: string;
  term?: string;
  content?: string;
  aclid?: string;
  cp1?: string;
}

export function logCampaignDetails(analytics: Analytics, params: CampaignDetailsParams): Promise<void> {
  return logStandardEvent(analytics, "campaign_details", params, ["source", "medium", "campaign"]);
}

export interface EarnVirtualCurrencyParams extends EventParams {
  virtual_currency_name: string;
  value: number;
}

export function logEarnVirtualCurrency(analytics: Analytics, params: EarnVirtualCurrencyParams): Promise<void> {
  return logStandardEvent(analytics, "earn_virtual_currency", params, ["virtual_currency_name", "value"]);
}

export interface GenerateLeadParams extends EventParams {
  currency?: string;
  value?: number;
}

export function logGenerateLead(analytics: Analytics, params: GenerateLeadParams = {}): Promise<void> {
  return logStandardEvent(analytics, "generate_lead", params);
}

export interface JoinGroupParams extends EventParams {
  group_id: string;
}

export function logJoinGroup(analytics: Analytics, params: JoinGroupParams): Promise<void> {
  return logStandardEvent(analytics, "join_group", params, ["group_id"]);
}

export interface LevelEndParams extends EventParams {
  level: number;
  success?: boolean;
}

export function logLevelEnd(analytics: Analytics, params: LevelEndParams): Promise<void> {
  return logStandardEvent(analytics, "level_end", params, ["level"]);
}

export interface LevelStartParams extends EventParams {
  level: number;
}

export function logLevelStart(analytics: Analytics, params: LevelStartParams): Promise<void> {
  return logStandardEvent(analytics, "level_start", params, ["level"]);
}

export interface LevelUpParams extends EventParams {
  level: number;
  character?: string;
}

export function logLevelUp(analytics: Analytics, params: LevelUpParams): Promise<void> {
  return logStandardEvent(analytics, "level_up", params, ["level"]);
}

export interface LoginParams extends EventParams {
  method: string;
}

export function logLogin(analytics: Analytics, params: LoginParams): Promise<void> {
  return logStandardEvent(analytics, "login", params, ["method"]);
}

export interface PostScoreParams extends EventParams {
  score: number;
  level?: number;
  character?: string;
}

export function logPostScore(analytics: Analytics, params: PostScoreParams): Promise<void> {
  return logStandardEvent(analytics, "post_score", params, ["score"]);
}

export interface PurchaseParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
  coupon?: string;
  affiliation?: string;
  shipping?: number;
  tax?: number;
  transaction_id?: string;
}

export function logPurchase(analytics: Analytics, params: PurchaseParams = {}): Promise<void> {
  return logStandardEvent(analytics, "purchase", params);
}

export interface RefundParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
  coupon?: string;
  affiliation?: string;
  shipping?: number;
  tax?: number;
  transaction_id?: string;
}

export function logRefund(analytics: Analytics, params: RefundParams = {}): Promise<void> {
  return logStandardEvent(analytics, "refund", params);
}

export interface RemoveFromCartParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
}

export function logRemoveFromCart(analytics: Analytics, params: RemoveFromCartParams = {}): Promise<void> {
  return logStandardEvent(analytics, "remove_from_cart", params);
}

export interface SearchParams extends EventParams {
  search_term: string;
  number_of_nights?: number;
  number_of_rooms?: number;
  number_of_passengers?: number;
  origin?: string;
  destination?: string;
  start_date?: string;
  end_date?: string;
  travel_class?: string;
}

export function logSearch(analytics: Analytics, params: SearchParams): Promise<void> {
  return logStandardEvent(analytics, "search", params, ["search_term"]);
}

export interface SelectContentParams extends EventParams {
  content_type: string;
  item_id: string;
}

export function logSelectContent(analytics: Analytics, params: SelectContentParams): Promise<void> {
  return logStandardEvent(analytics, "select_content", params, ["content_type", "item_id"]);
}

export interface SelectItemParams extends EventParams {
  content_type: string;
  item_list_id: string;
  item_list_name: string;
  items?: AnalyticsItem[];
}

export function logSelectItem(analytics: Analytics, params: SelectItemParams): Promise<void> {
  return logStandardEvent(analytics, "select_item", params, ["content_type", "item_list_id", "item_list_name"]);
}

export interface SelectPromotionParams extends EventParams {
  creative_name: string;
  creative_slot: string;
  location_id: string;
  promotion_id: string;
  promotion_name: string;
  items?: AnalyticsItem[];
}

export function logSelectPromotion(analytics: Analytics, params: SelectPromotionParams): Promise<void> {
  return logStandardEvent(analytics, "select_promotion", params, ["creative_name", "creative_slot", "location_id", "promotion_id", "promotion_name"]);
}

export interface SetCheckoutOptionParams extends EventParams {
  checkout_step?: number;
  checkout_option?: string;
}

export function logSetCheckoutOption(analytics: Analytics, params: SetCheckoutOptionParams = {}): Promise<void> {
  return logStandardEvent(analytics, "set_checkout_option", params);
}

export interface ShareParams extends EventParams {
  content_type: string;
  item_id: string;
  method: string;
}

export function logShare(analytics: Analytics, params: ShareParams): Promise<void> {
  return logStandardEvent(analytics, "share", params, ["content_type", "item_id", "method"]);
}

export interface SignUpParams extends EventParams {
  method: string;
}

export function logSignUp(analytics: Analytics, params: SignUpParams): Promise<void> {
  return logStandardEvent(analytics, "sign_up", params, ["method"]);
}

export interface SpendVirtualCurrencyParams extends EventParams {
  item_name: string;
  virtual_currency_name: string;
  value: number;
}

export function logSpendVirtualCurrency(analytics: Analytics, params: SpendVirtualCurrencyParams): Promise<void> {
  return logStandardEvent(analytics, "spend_virtual_currency", params, ["item_name", "virtual_currency_name", "value"]);
}

export interface UnlockAchievementParams extends EventParams {
  achievement_id: string;
}

export function logUnlockAchievement(analytics: Analytics, params: UnlockAchievementParams): Promise<void> {
  return logStandardEvent(analytics, "unlock_achievement", params, ["achievement_id"]);
}

export interface ViewCartParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
}

export function logViewCart(analytics: Analytics, params: ViewCartParams = {}): Promise<void> {
  return logStandardEvent(analytics, "view_cart", params);
}

export interface ViewItemParams extends EventParams {
  items?: AnalyticsItem[];
  currency?: string;
  value?: number;
}

export function logViewItem(analytics: Analytics, params: ViewItemParams = {}): Promise<void> {
  return logStandardEvent(analytics, "view_item", params);
}

export interface ViewItemListParams extends EventParams {
  items?: AnalyticsItem[];
  item_list_id?: string;
  item_list_name?: string;
}

export function logViewItemList(analytics: Analytics, params: ViewItemListParams = {}): Promise<void> {
  return logStandardEvent(analytics, "view_item_list", params);
}

export interface ViewPromotionParams extends EventParams {
  items?: AnalyticsItem[];
  location_id?: string;
  creative_name?: string;
  creative_slot?: string;
  promotion_id?: string;
  promotion_name?: string;
}

export function logViewPromotion(analytics: Analytics, params: ViewPromotionParams = {}): Promise<void> {
  return logStandardEvent(analytics, "view_promotion", params);
}

export interface ViewSearchResultsParams extends EventParams {
  search_term: string;
}

export function logViewSearchResults(analytics: Analytics, params: ViewSearchResultsParams): Promise<void> {
  return logStandardEvent(analytics, "view_search_results", params, ["search_term"]);
}
