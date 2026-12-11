import FirebaseAnalytics
import NshFirebaseBridge

@_cdecl("nshfb_register_analytics")
public func nshfbRegisterAnalytics() {
    Bridge.register("analytics", ["firebase.analytics.appInstanceId": appInstanceId])
}

@MainActor
private func appInstanceId(_ args: [String: Any], _ reply: @escaping Reply) {
    Bridge.withApp(reply) {
        var value: [String: Any] = [:]
        value["id"] = Analytics.appInstanceID()
        reply(.success(value))
    }
}
