import Foundation
import UniformTypeIdentifiers

#if os(iOS)
    import Photos
#endif

enum StorageFiles {
    static let folder = "nsh-firebase-copies"

    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.on(.storageCopyUri, needsApp: false) {
            (args: StorageCopyUriArgs, answer: Answer<StorageCopyUriReply>) in
            if args.uri.hasPrefix("ph://") {
                copyAsset(String(args.uri.dropFirst("ph://".count)), answer)
            } else if let url = URL(string: args.uri), url.isFileURL {
                copyFile(url, answer)
            } else {
                throw BridgeError("core/invalid-argument", "copyUri takes a ph:// or file:// uri")
            }
        }
        return handlers
    }

    private static let unreadable = BridgeError("storage/file-not-found", "there is no readable file at the uri")

    private static func target(_ fileExtension: String) throws -> URL {
        let caches = try FileManager.default.url(
            for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        let directory = caches.appendingPathComponent(folder, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let name = UUID().uuidString
        return directory.appendingPathComponent(fileExtension.isEmpty ? name : "\(name).\(fileExtension)")
    }

    private static func reply(_ path: URL, _ contentType: String?) throws -> StorageCopyUriReply {
        let size = try FileManager.default.attributesOfItem(atPath: path.path)[.size] as? NSNumber
        return StorageCopyUriReply(path: path.path, contentType: contentType, size: size?.int64Value ?? 0)
    }

    private static func copyFile(_ source: URL, _ answer: Answer<StorageCopyUriReply>) {
        DispatchQueue.global(qos: .userInitiated).async {
            let scoped = source.startAccessingSecurityScopedResource()
            defer { if scoped { source.stopAccessingSecurityScopedResource() } }
            do {
                var directory: ObjCBool = false
                guard FileManager.default.fileExists(atPath: source.path, isDirectory: &directory),
                    !directory.boolValue
                else { return answer.fail(unreadable) }
                let copy = try target(source.pathExtension.lowercased())
                try FileManager.default.copyItem(at: source, to: copy)
                answer(try reply(copy, UTType(filenameExtension: source.pathExtension)?.preferredMIMEType))
            } catch {
                answer.fail(BridgeError("storage/unknown", "the file could not be copied", sdk: error))
            }
        }
    }

    private static func copyAsset(_ identifier: String, _ answer: Answer<StorageCopyUriReply>) {
        #if os(iOS)
            let status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
            if status == .authorized || status == .limited {
                return writeAsset(identifier, answer)
            }
            guard status == .notDetermined,
                Bundle.main.object(forInfoDictionaryKey: "NSPhotoLibraryUsageDescription") != nil
            else { return answer.fail(noAccess) }
            PHPhotoLibrary.requestAuthorization(for: .readWrite) { granted in
                guard granted == .authorized || granted == .limited else { return answer.fail(noAccess) }
                writeAsset(identifier, answer)
            }
        #else
            answer.fail(BridgeError("core/unavailable", "a ph:// uri is read on iOS"))
        #endif
    }

    #if os(iOS)
        private static let noAccess = BridgeError(
            "storage/file-not-found", "the app has no access to the photo library")

        private static func writeAsset(_ identifier: String, _ answer: Answer<StorageCopyUriReply>) {
            guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [identifier], options: nil).firstObject
            else { return answer.fail(unreadable) }
            let resources = PHAssetResource.assetResources(for: asset)
            let preferred: [PHAssetResourceType] = [.fullSizePhoto, .fullSizeVideo, .photo, .video, .audio]
            guard let resource = preferred.lazy.compactMap({ type in resources.first { $0.type == type } }).first
                ?? resources.first
            else { return answer.fail(unreadable) }
            do {
                let type = UTType(resource.uniformTypeIdentifier)
                let original = (resource.originalFilename as NSString).pathExtension
                let copy = try target(type?.preferredFilenameExtension ?? original.lowercased())
                let options = PHAssetResourceRequestOptions()
                options.isNetworkAccessAllowed = true
                PHAssetResourceManager.default().writeData(for: resource, toFile: copy, options: options) { error in
                    do {
                        if let error { throw error }
                        answer(try reply(copy, type?.preferredMIMEType))
                    } catch {
                        try? FileManager.default.removeItem(at: copy)
                        answer.fail(BridgeError("storage/unknown", "the photo could not be copied", sdk: error))
                    }
                }
            } catch {
                answer.fail(BridgeError("storage/unknown", "the photo could not be copied", sdk: error))
            }
        }
    #endif
}
