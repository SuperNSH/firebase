import Foundation
import NshFirebaseBridge

#if os(iOS)
    import FirebaseInAppMessaging
    import UIKit
#endif

@_cdecl("nshfb_register_in_app_messaging")
public func nshfbRegisterInAppMessaging() {
    #if os(iOS)
        Bridge.register(
            .inAppMessaging, InAppMessagingCalls.handlers,
            afterConfigure: { MessageDisplay.shared.install() })
    #endif
}

#if os(iOS)
    enum InAppMessagingCalls {
        static var handlers: Handlers {
            var handlers = Handlers()
            handlers.on(.inAppMessagingTriggerEvent) {
                (args: InAppMessagingTriggerEventArgs, answer: Answer<Empty>) in
                guard !args.name.isEmpty else {
                    throw BridgeError("core/invalid-argument", "triggerEvent needs an event name")
                }
                MessageDisplay.shared.install()
                InAppMessaging.inAppMessaging().triggerEvent(args.name)
                answer()
            }
            handlers.on(.inAppMessagingSetSuppressed) {
                (args: InAppMessagingSetSuppressedArgs, answer: Answer<Empty>) in
                MessageDisplay.shared.install()
                InAppMessaging.inAppMessaging().messageDisplaySuppressed = args.suppressed
                answer()
            }
            handlers.on(.inAppMessagingSetDataCollectionEnabled) {
                (args: InAppMessagingSetDataCollectionEnabledArgs, answer: Answer<Empty>) in
                InAppMessaging.inAppMessaging().automaticDataCollectionEnabled = args.enabled
                answer()
            }
            handlers.on(.inAppMessagingStatus) { (_: Empty, answer: Answer<InAppMessagingStatusReply>) in
                let messaging = InAppMessaging.inAppMessaging()
                answer(
                    InAppMessagingStatusReply(
                        suppressed: messaging.messageDisplaySuppressed,
                        dataCollectionEnabled: messaging.automaticDataCollectionEnabled))
            }
            handlers.on(.inAppMessagingSetCustomDisplay) {
                (args: InAppMessagingSetCustomDisplayArgs, answer: Answer<Empty>) in
                MessageDisplay.shared.custom = args.enabled
                MessageDisplay.shared.install()
                answer()
            }
            handlers.on(.inAppMessagingReport) { (args: InAppMessagingReportArgs, answer: Answer<Empty>) in
                try MessageDisplay.shared.report(args.messageId, args.action, args.detail)
                answer()
            }
            return handlers
        }
    }

    @MainActor
    final class MessageDisplay: NSObject, InAppMessagingDisplay {
        static let shared = MessageDisplay()

        private struct Shown {
            let message: InAppMessagingDisplayMessage
            let delegate: InAppMessagingDisplayDelegate
            let actions: [String: InAppMessagingAction]
        }

        var custom = false
        private var shown: [String: Shown] = [:]

        func install() {
            InAppMessaging.inAppMessaging().messageDisplayComponent = self
        }

        nonisolated func displayMessage(
            _ message: InAppMessagingDisplayMessage, displayDelegate: InAppMessagingDisplayDelegate
        ) {
            DispatchQueue.main.async {
                MainActor.assumeIsolated { self.show(message, displayDelegate) }
            }
        }

        private func show(
            _ message: InAppMessagingDisplayMessage, _ delegate: InAppMessagingDisplayDelegate
        ) {
            let content = MessageContent(message)
            let id = message.campaignInfo.messageID
            shown[id] = Shown(message: message, delegate: delegate, actions: content.actions)
            if custom {
                Bridge.emit(.inAppMessagingDisplay, ["message": content.json])
            } else {
                present(id, content)
            }
        }

        private func present(_ id: String, _ content: MessageContent) {
            guard let presenter = Self.presenter() else {
                try? report(id, "error", nil)
                return
            }
            let alert = UIAlertController(title: content.title, message: content.body, preferredStyle: .alert)
            for button in content.buttons {
                alert.addAction(
                    UIAlertAction(title: button.title, style: .default) { _ in
                        try? self.report(id, "click", button.id)
                    })
            }
            alert.addAction(
                UIAlertAction(title: "Close", style: .cancel) { _ in
                    try? self.report(id, "dismiss", "clickedCancel")
                })
            presenter.present(alert, animated: true) { try? self.report(id, "impression", nil) }
        }

        func report(_ id: String, _ action: String, _ detail: String?) throws {
            guard let current = shown[id] else {
                throw BridgeError("in-app-messaging/sdk-error", "no in-app message with that id is on screen")
            }
            let campaign = MessageContent.campaign(current.message)
            switch action {
            case "impression":
                current.delegate.impressionDetected?(for: current.message)
                Bridge.emit(.inAppMessagingImpression, ["campaign": campaign])
            case "click":
                shown[id] = nil
                let chosen =
                    current.actions[detail ?? "action"]
                    ?? InAppMessagingAction(actionText: nil, actionURL: nil)
                current.delegate.messageClicked?(current.message, with: chosen)
                var clicked: [String: Any] = [:]
                if let url = chosen.actionURL { clicked["actionUrl"] = url.absoluteString }
                if let text = chosen.actionText { clicked["buttonText"] = text }
                Bridge.emit(.inAppMessagingClicked, ["campaign": campaign, "action": clicked])
            case "dismiss":
                shown[id] = nil
                current.delegate.messageDismissed?(current.message, dismissType: Self.dismissType(detail))
                Bridge.emit(.inAppMessagingDismissed, ["campaign": campaign, "reason": detail ?? "unknown"])
            case "error":
                shown[id] = nil
                let error = InAppMessagingDisplayRenderError(
                    detail == "imageDataInvalid" ? .imageDataInvalid : .unspecifiedError)
                current.delegate.displayError?(for: current.message, error: error)
                Bridge.emit(
                    .inAppMessagingDisplayError, ["campaign": campaign, "code": "in-app-messaging/sdk-error"])
            default:
                throw BridgeError("core/invalid-argument", "report takes impression, click, dismiss or error")
            }
        }

        private static func dismissType(_ detail: String?) -> InAppMessagingDismissType {
            switch detail {
            case "swipe": return .typeUserSwipe
            case "clickedCancel": return .typeUserTapClose
            case "auto": return .typeAuto
            default: return .unspecified
            }
        }

        private static func presenter() -> UIViewController? {
            let windows = UIApplication.shared.connectedScenes
                .compactMap { $0 as? UIWindowScene }
                .flatMap(\.windows)
            var top = (windows.first { $0.isKeyWindow } ?? windows.first)?.rootViewController
            while let presented = top?.presentedViewController { top = presented }
            return top
        }
    }

    struct MessageContent {
        struct Button {
            let id: String
            let title: String
        }

        private(set) var json: [String: Any] = [:]
        private(set) var actions: [String: InAppMessagingAction] = [:]
        private(set) var buttons: [Button] = []
        private(set) var title: String?
        private(set) var body: String?

        init(_ message: InAppMessagingDisplayMessage) {
            json["campaign"] = Self.campaign(message)
            json["messageType"] = Self.type(message.type)
            if let data = message.appData {
                json["data"] = Dictionary(
                    data.map { ("\($0.key)", "\($0.value)") }, uniquingKeysWith: { first, _ in first })
            }
            switch message {
            case let card as InAppMessagingCardDisplay:
                describe(card.title, card.body, card.textColor, card.displayBackgroundColor)
                json["imageUrl"] = card.portraitImageData.imageURL
                json["landscapeImageUrl"] = card.landscapeImageData?.imageURL
                add("primary", "primaryAction", card.primaryActionButton, card.primaryActionURL)
                add("secondary", "secondaryAction", card.secondaryActionButton, card.secondaryActionURL)
            case let modal as InAppMessagingModalDisplay:
                describe(modal.title, modal.bodyText, modal.textColor, modal.displayBackgroundColor)
                json["imageUrl"] = modal.imageData?.imageURL
                add("action", "action", modal.actionButton, modal.actionURL)
            case let banner as InAppMessagingBannerDisplay:
                describe(banner.title, banner.bodyText, banner.textColor, banner.displayBackgroundColor)
                json["imageUrl"] = banner.imageData?.imageURL
                add("action", "action", nil, banner.actionURL)
            case let image as InAppMessagingImageOnlyDisplay:
                title = message.campaignInfo.campaignName
                json["imageUrl"] = image.imageData.imageURL
                add("action", "action", nil, image.actionURL)
            default:
                title = message.campaignInfo.campaignName
            }
        }

        static func campaign(_ message: InAppMessagingDisplayMessage) -> [String: Any] {
            [
                "campaignId": message.campaignInfo.messageID,
                "campaignName": message.campaignInfo.campaignName,
                "isTestMessage": message.campaignInfo.renderAsTestMessage,
            ]
        }

        private static func type(_ type: InAppMessagingDisplayMessageType) -> String {
            switch type {
            case .modal: return "modal"
            case .banner: return "banner"
            case .imageOnly: return "imageOnly"
            case .card: return "card"
            @unknown default: return "unknown"
            }
        }

        private mutating func describe(
            _ title: String, _ body: String?, _ text: UIColor, _ background: UIColor
        ) {
            self.title = title
            self.body = body
            json["title"] = Self.text(title, text)
            json["body"] = body.map { Self.text($0, text) }
            json["backgroundHexColor"] = Self.hex(background)
        }

        private mutating func add(
            _ id: String, _ key: String, _ button: InAppMessagingActionButton?, _ url: URL?
        ) {
            guard button != nil || url != nil else { return }
            var action: [String: Any] = ["id": id]
            action["actionUrl"] = url?.absoluteString
            action["buttonText"] = button?.buttonText
            action["buttonTextHexColor"] = button.flatMap { Self.hex($0.buttonTextColor) }
            action["buttonBackgroundHexColor"] = button.flatMap { Self.hex($0.buttonBackgroundColor) }
            json[key] = action
            actions[id] = InAppMessagingAction(actionText: button?.buttonText, actionURL: url)
            buttons.append(Button(id: id, title: button?.buttonText ?? "Open"))
        }

        private static func text(_ text: String, _ color: UIColor) -> [String: Any] {
            var json: [String: Any] = ["text": text]
            json["hexColor"] = hex(color)
            return json
        }

        private static func hex(_ color: UIColor) -> String? {
            var red: CGFloat = 0
            var green: CGFloat = 0
            var blue: CGFloat = 0
            var alpha: CGFloat = 0
            guard color.getRed(&red, green: &green, blue: &blue, alpha: &alpha) else { return nil }
            let byte = { (part: CGFloat) in Int((min(max(part, 0), 1) * 255).rounded()) }
            return String(format: "#%02X%02X%02X", byte(red), byte(green), byte(blue))
        }
    }
#endif
