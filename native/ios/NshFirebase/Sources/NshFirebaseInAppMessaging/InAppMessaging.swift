import NshFirebaseBridge

#if os(iOS)
    import FirebaseInAppMessaging
#endif

@_cdecl("nshfb_register_in_app_messaging")
public func nshfbRegisterInAppMessaging() {}
