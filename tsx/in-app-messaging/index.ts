import {
  CODES,
  FirebaseError,
  getApp,
  knownCapabilities,
  nativeCall,
  nativeOn,
  type FirebaseApp,
  type WireCalls,
  type WireEvents,
} from "../core";

export { SDK_VERSION } from "../core";

export type InAppMessagingCampaign = WireEvents["firebase.inAppMessaging.impression"]["campaign"];

export type InAppMessagingStatus = WireCalls["firebase.inAppMessaging.status"]["reply"];

export type InAppMessagingReport = WireCalls["firebase.inAppMessaging.report"]["args"]["action"];

export type InAppMessagingDismissType = "swipe" | "clickedCancel" | "auto" | "unknown";

export type InAppMessageType = "banner" | "modal" | "card" | "imageOnly" | "unknown";

export interface InAppMessagingAction {
  actionUrl?: string;
  buttonText?: string;
}

export interface InAppMessagingClickEvent {
  campaign: InAppMessagingCampaign;
  action?: InAppMessagingAction;
}

export interface InAppMessagingImpressionEvent {
  campaign: InAppMessagingCampaign;
}

export interface InAppMessagingDismissEvent {
  campaign: InAppMessagingCampaign;
  reason?: string;
}

export interface InAppMessagingDisplayErrorEvent {
  campaign: InAppMessagingCampaign;
  error: FirebaseError;
}

export interface InAppMessageText {
  text: string;
  hexColor?: string;
}

export interface InAppMessageAction extends InAppMessagingAction {
  id: string;
  buttonTextHexColor?: string;
  buttonBackgroundHexColor?: string;
}

export interface InAppMessageContent {
  campaign?: InAppMessagingCampaign;
  messageType?: InAppMessageType;
  title?: InAppMessageText;
  body?: InAppMessageText;
  imageUrl?: string;
  landscapeImageUrl?: string;
  backgroundHexColor?: string;
  action?: InAppMessageAction;
  primaryAction?: InAppMessageAction;
  secondaryAction?: InAppMessageAction;
  data?: Record<string, string>;
}

export class InAppMessage {
  private readonly ended = false;

  constructor(
    private readonly product: InAppMessaging,
    readonly content: InAppMessageContent,
  ) {}

  get campaignId(): string {
    return this.content.campaign?.campaignId ?? "";
  }

  get messageType(): InAppMessageType {
    return this.content.messageType ?? "unknown";
  }

  impress(): Promise<void> {
    return this.product.report(this.campaignId, "impression");
  }

  click(action: Pick<InAppMessageAction, "id">): Promise<void> {
    return this.end("click", action.id);
  }

  dismiss(type: InAppMessagingDismissType = "clickedCancel"): Promise<void> {
    return this.end("dismiss", type);
  }

  reportError(reason: string): Promise<void> {
    return this.end("error", reason);
  }

  private async end(action: InAppMessagingReport, detail: string): Promise<void> {
    if (this.ended) return;
    await this.product.report(this.campaignId, action, detail);
  }
}

function checkEnabled(method: string, enabled: boolean): void {
  if (typeof enabled !== "boolean") {
    throw new FirebaseError(CODES.invalidArgument, `inAppMessaging.${method} needs a boolean`);
  }
}

export class InAppMessaging {
  constructor(readonly app: FirebaseApp) {}

  isSupported(): boolean {
    return knownCapabilities()?.products.includes("inAppMessaging") ?? false;
  }

  async triggerEvent(eventId: string): Promise<void> {
    if (typeof eventId !== "string" || eventId === "") {
      throw new FirebaseError(CODES.invalidArgument, "inAppMessaging.triggerEvent needs a non-empty event");
    }
    await nativeCall("firebase.inAppMessaging.triggerEvent", { name: eventId });
  }

  async setSuppressed(suppressed: boolean): Promise<void> {
    checkEnabled("setSuppressed", suppressed);
    await nativeCall("firebase.inAppMessaging.setSuppressed", { suppressed: !suppressed });
  }

  async setDataCollectionEnabled(enabled: boolean): Promise<void> {
    checkEnabled("setDataCollectionEnabled", enabled);
    await nativeCall("firebase.inAppMessaging.setDataCollectionEnabled", { enabled });
  }

  status(): Promise<InAppMessagingStatus> {
    return nativeCall("firebase.inAppMessaging.status", {});
  }

  async setCustomDisplayEnabled(enabled: boolean): Promise<void> {
    checkEnabled("setCustomDisplayEnabled", enabled);
    await nativeCall("firebase.inAppMessaging.setCustomDisplay", { enabled });
  }

  async report(messageId: string, action: InAppMessagingReport, detail?: string): Promise<void> {
    if (typeof messageId !== "string" || messageId === "") {
      throw new FirebaseError(CODES.invalidArgument, "inAppMessaging.report needs a non-empty message id");
    }
    await nativeCall("firebase.inAppMessaging.report", {
      messageId,
      action,
      ...(detail === undefined ? {} : { detail }),
    });
  }

  onMessageDisplay(listener: (message: InAppMessage) => void): () => void {
    return nativeOn("firebase.inAppMessaging.display", ({ message }) =>
      listener(new InAppMessage(this, (message ?? {}) as InAppMessageContent)),
    );
  }

  onMessageImpression(listener: (event: InAppMessagingImpressionEvent) => void): () => void {
    nativeOn("firebase.inAppMessaging.impression", listener);
    return () => {};
  }

  onMessageClicked(listener: (event: InAppMessagingClickEvent) => void): () => void {
    return nativeOn("firebase.inAppMessaging.clicked", (event) => listener(event as InAppMessagingClickEvent));
  }

  onMessageDismissed(listener: (event: InAppMessagingDismissEvent) => void): () => void {
    return nativeOn("firebase.inAppMessaging.dismissed", listener);
  }

  onMessageDisplayError(listener: (event: InAppMessagingDisplayErrorEvent) => void): () => void {
    return nativeOn("firebase.inAppMessaging.displayError", ({ campaign, code }) =>
      listener({ campaign, error: new FirebaseError(code, "the in-app message was not displayed") }),
    );
  }
}

export function getInAppMessaging(app: FirebaseApp = getApp()): InAppMessaging {
  return new InAppMessaging(app);
}

export async function isMessagesDisplaySuppressed(inAppMessaging: InAppMessaging): Promise<boolean> {
  return (await inAppMessaging.status()).suppressed;
}

export function setMessagesDisplaySuppressed(inAppMessaging: InAppMessaging, enabled: boolean): Promise<void> {
  return inAppMessaging.setSuppressed(enabled);
}

export async function isAutomaticDataCollectionEnabled(inAppMessaging: InAppMessaging): Promise<boolean> {
  return (await inAppMessaging.status()).dataCollectionEnabled;
}

export function setAutomaticDataCollectionEnabled(inAppMessaging: InAppMessaging, enabled: boolean): Promise<void> {
  return inAppMessaging.setDataCollectionEnabled(enabled);
}

export function triggerEvent(inAppMessaging: InAppMessaging, eventId: string): Promise<void> {
  return inAppMessaging.triggerEvent(eventId);
}
