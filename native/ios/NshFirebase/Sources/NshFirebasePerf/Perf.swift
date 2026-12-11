import Foundation
import NshFirebaseBridge

#if os(iOS)
    import FirebasePerformance
#endif

@_cdecl("nshfb_register_perf")
public func nshfbRegisterPerf() {
    #if os(iOS)
        Bridge.register(.perf, PerfCalls.handlers)
    #endif
}

#if os(iOS)
    enum PerfCalls {
        @MainActor private static var traces: [String: Trace] = [:]
        @MainActor private static var metrics: [String: HTTPMetric] = [:]

        private static let methods: [String: HTTPMethod] = [
            "GET": .get, "POST": .post, "PUT": .put, "DELETE": .delete, "HEAD": .head,
            "PATCH": .patch, "OPTIONS": .options, "TRACE": .trace, "CONNECT": .connect,
        ]

        static var handlers: Handlers {
            var handlers = Handlers()
            handlers.on(.perfStartTrace) { (args: PerfStartTraceArgs, answer: Answer<PerfStartTraceReply>) in
                guard isTraceName(args.name) else { throw failure("invalid trace name") }
                guard let trace = Performance.sharedInstance().trace(name: args.name) else {
                    throw failure("Firebase Performance could not start the trace")
                }
                trace.start()
                let id = UUID().uuidString
                traces[id] = trace
                answer(PerfStartTraceReply(id: id))
            }
            handlers.on(.perfStopTrace) { (args: PerfStopTraceArgs, answer: Answer<Empty>) in
                guard let trace = traces.removeValue(forKey: args.id) else { throw failure("unknown trace id") }
                args.metrics?.forEach { trace.setValue($0.value, forMetric: $0.key) }
                args.attributes?.forEach { trace.setValue($0.value, forAttribute: $0.key) }
                trace.stop()
                answer()
            }
            handlers.on(.perfStartHttpMetric) {
                (args: PerfStartHttpMetricArgs, answer: Answer<PerfStartHttpMetricReply>) in
                let metric = try httpMetric(args.url, args.method)
                metric.start()
                let id = UUID().uuidString
                metrics[id] = metric
                answer(PerfStartHttpMetricReply(id: id))
            }
            handlers.on(.perfStopHttpMetric) { (args: PerfStopHttpMetricArgs, answer: Answer<Empty>) in
                guard let metric = metrics.removeValue(forKey: args.id) else { throw failure("unknown metric id") }
                if let code = args.responseCode { metric.responseCode = Int(code) }
                if let sent = args.requestBytes { metric.requestPayloadSize = Int(sent) }
                if let received = args.responseBytes { metric.responsePayloadSize = Int(received) }
                if let type = args.contentType { metric.responseContentType = type }
                args.attributes?.forEach { metric.setValue($0.value, forAttribute: $0.key) }
                metric.stop()
                answer()
            }
            handlers.on(.perfSetCollectionEnabled) { (args: PerfSetCollectionEnabledArgs, answer: Answer<Empty>) in
                Performance.sharedInstance().isDataCollectionEnabled = args.enabled
                answer()
            }
            handlers.on(.perfIsCollectionEnabled) {
                (_: Empty, answer: Answer<PerfIsCollectionEnabledReply>) in
                let enabled = Performance.sharedInstance().isDataCollectionEnabled
                answer(PerfIsCollectionEnabledReply(enabled: enabled))
            }
            handlers.on(.perfSetInstrumentationEnabled) {
                (args: PerfSetInstrumentationEnabledArgs, answer: Answer<Empty>) in
                Performance.sharedInstance().isInstrumentationEnabled = args.enabled
                answer()
            }
            handlers.onObject(.perfRecordHttpMetric) { args, answer in
                guard PerfArguments.canRecordHttpMetric(args) else { return answer(["recorded": false]) }
                try record(PerfArguments.httpMetric(args), answer)
            }
            return handlers
        }

        @MainActor
        private static func record(_ args: HttpMetricArguments, _ answer: Answer<[String: Any]>) throws {
            let metric = try httpMetric(args.url.absoluteString, args.method)
            metric.responseCode = args.status
            if let sent = args.requestBytes { metric.requestPayloadSize = sent }
            if let received = args.responseBytes { metric.responsePayloadSize = received }
            let started = Date()
            metric.start()
            // why: the SDK takes no duration, it only times start to stop.
            DispatchQueue.main.asyncAfter(deadline: .now() + args.duration) {
                guard args.matches(elapsed: Date().timeIntervalSince(started)) else {
                    answer.fail(failure("the app was too busy to time the metric"))
                    return
                }
                metric.stop()
                answer(["recorded": true])
            }
        }

        private static func httpMetric(_ url: String, _ method: String) throws -> HTTPMetric {
            guard let url = URL(string: url), url.host != nil else { throw failure("not a url") }
            guard let method = methods[method.uppercased()] else { throw failure("unknown http method") }
            guard let metric = HTTPMetric(url: url, httpMethod: method) else {
                throw failure("Firebase Performance could not create the metric")
            }
            return metric
        }

        private static func isTraceName(_ name: String) -> Bool {
            (1...100).contains(name.count) && !name.hasPrefix("_") && !name.hasSuffix("_")
                && name == name.trimmingCharacters(in: .whitespaces)
        }

        private static func failure(_ message: String) -> BridgeError {
            BridgeError("perf/sdk-error", message)
        }
    }
#endif
