import NshFirebaseBridge

#if os(iOS)
    import FirebaseAppDistribution
#endif

@_cdecl("nshfb_register_app_distribution")
public func nshfbRegisterAppDistribution() {}
