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
        private weak var onScreen: MessageViewController?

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
            var buttons = content.buttons.map { button in
                MessageViewController.Button(title: button.title) { self.close(id, "click", button.id) }
            }
            buttons.append(.init(title: "Close") { self.close(id, "dismiss", "clickedCancel") })
            let heading = content.imageOnly && content.image != nil ? nil : content.title
            let controller = MessageViewController(
                title: heading, body: content.body, image: content.image, buttons: buttons)
            onScreen = controller
            presenter.present(controller, animated: true) { try? self.report(id, "impression", nil) }
        }

        private func close(_ id: String, _ action: String, _ detail: String) {
            guard let onScreen else {
                try? report(id, action, detail)
                return
            }
            onScreen.dismiss(animated: true) { try? self.report(id, action, detail) }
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

    final class MessageViewController: UIViewController {
        struct Button {
            let title: String
            let press: () -> Void
        }

        private let heading: String?
        private let message: String?
        private let image: Data?
        private let buttons: [Button]

        init(title: String?, body: String?, image: Data?, buttons: [Button]) {
            heading = title
            message = body
            self.image = image
            self.buttons = buttons
            super.init(nibName: nil, bundle: nil)
            modalPresentationStyle = .overFullScreen
            modalTransitionStyle = .crossDissolve
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        func press(_ index: Int) {
            guard buttons.indices.contains(index) else { return }
            buttons[index].press()
        }

        override func viewDidLoad() {
            super.viewDidLoad()
            view.backgroundColor = UIColor.black.withAlphaComponent(0.4)
            let card = UIView()
            card.backgroundColor = .systemBackground
            card.layer.cornerRadius = 14
            let scroll = UIScrollView()
            let stack = UIStackView()
            stack.axis = .vertical
            stack.spacing = 12
            for child in [card, scroll, stack] as [UIView] { child.translatesAutoresizingMaskIntoConstraints = false }
            view.addSubview(card)
            card.addSubview(scroll)
            scroll.addSubview(stack)

            let safe = view.safeAreaLayoutGuide
            let width = card.widthAnchor.constraint(equalTo: safe.widthAnchor, constant: -48)
            width.priority = .defaultHigh
            let height = scroll.heightAnchor.constraint(equalTo: stack.heightAnchor)
            height.priority = .defaultHigh
            NSLayoutConstraint.activate([
                card.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
                card.centerYAnchor.constraint(equalTo: safe.centerYAnchor),
                card.widthAnchor.constraint(lessThanOrEqualToConstant: 400),
                card.heightAnchor.constraint(lessThanOrEqualTo: safe.heightAnchor, constant: -32),
                width, height,
                scroll.topAnchor.constraint(equalTo: card.topAnchor, constant: 16),
                scroll.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -16),
                scroll.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 16),
                scroll.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -16),
                stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
                stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
                stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
                stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
                stack.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
            ])
            fill(stack)
        }

        private func fill(_ stack: UIStackView) {
            if let picture = image.flatMap({ UIImage(data: $0) }) {
                let shown = UIImageView(image: picture)
                shown.contentMode = .scaleAspectFit
                shown.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
                stack.addArrangedSubview(shown)
                shown.heightAnchor.constraint(lessThanOrEqualTo: view.heightAnchor, multiplier: 0.5).isActive = true
            }
            for (text, style) in [(heading, UIFont.TextStyle.headline), (message, UIFont.TextStyle.body)] {
                guard let text, !text.isEmpty else { continue }
                let label = UILabel()
                label.text = text
                label.font = .preferredFont(forTextStyle: style)
                label.adjustsFontForContentSizeCategory = true
                label.numberOfLines = 0
                label.textAlignment = .center
                stack.addArrangedSubview(label)
            }
            for (index, button) in buttons.enumerated() {
                let control = UIButton(type: .system)
                control.setTitle(button.title, for: .normal)
                control.addAction(UIAction { [weak self] _ in self?.press(index) }, for: .touchUpInside)
                stack.addArrangedSubview(control)
            }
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
        private(set) var image: Data?
        private(set) var imageOnly = false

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
                image = card.portraitImageData.imageRawData
                json["landscapeImageUrl"] = card.landscapeImageData?.imageURL
                add("primary", "primaryAction", card.primaryActionButton, card.primaryActionURL)
                add("secondary", "secondaryAction", card.secondaryActionButton, card.secondaryActionURL)
            case let modal as InAppMessagingModalDisplay:
                describe(modal.title, modal.bodyText, modal.textColor, modal.displayBackgroundColor)
                json["imageUrl"] = modal.imageData?.imageURL
                image = modal.imageData?.imageRawData
                add("action", "action", modal.actionButton, modal.actionURL)
            case let banner as InAppMessagingBannerDisplay:
                describe(banner.title, banner.bodyText, banner.textColor, banner.displayBackgroundColor)
                json["imageUrl"] = banner.imageData?.imageURL
                image = banner.imageData?.imageRawData
                add("action", "action", nil, banner.actionURL)
            case let picture as InAppMessagingImageOnlyDisplay:
                title = message.campaignInfo.campaignName
                json["imageUrl"] = picture.imageData.imageURL
                image = picture.imageData.imageRawData
                imageOnly = true
                add("action", "action", nil, picture.actionURL)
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
