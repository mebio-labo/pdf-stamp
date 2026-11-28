import Darwin
import Foundation

struct ApiIssue: Error, Decodable, Sendable {
    let code: String
    let message: String
    let detail: String?
    let fields: [FieldIssue]?

    init(_ code: String, _ message: String, detail: String? = nil, fields: [FieldIssue]? = nil) {
        self.code = code
        self.message = message
        self.detail = detail
        self.fields = fields
    }

    static func unavailable(_ status: Int32) -> Self {
        Self("RESULT_UNAVAILABLE", "処理に失敗しました（エラー番号 \(status)）。")
    }
}

struct FieldIssue: Decodable, Sendable {
    let key: String
    let reason: String
}

struct LibraryWarning: Decodable, Sendable {
    let code: String
    let message: String
}

struct AppDefaults: Decodable, Sendable {
    struct Watermark: Decodable, Sendable {
        let size: WatermarkSize
        let color: String
        let opacityPercent: Int64
        let rotationDeg: Double
        let position: Position
        let offsetXMm: Double
        let offsetYMm: Double
    }

    struct Bounds: Decodable, Sendable {
        let min: Double
        let max: Double

        var range: ClosedRange<Double>? {
            guard min.isFinite, max.isFinite, min < max else { return nil }
            return min...max
        }
    }

    struct Limits: Decodable, Sendable {
        let textMaxChars: Int
        let sizePercent: Bounds
        let sizePt: Bounds
        let opacityPercent: Bounds
        let rotationDeg: Bounds
        let offsetMm: Bounds
        let ownerPasswordMaxChars: Int
    }

    let watermark: Watermark
    let sizePtInitial: Double
    let limits: Limits
}

enum WatermarkSize: Codable, Sendable {
    case percent(Int64)
    case points(Double)

    private enum CodingKeys: String, CodingKey { case percent, pt }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if container.contains(.percent), !container.contains(.pt) {
            self = .percent(try container.decode(Int64.self, forKey: .percent))
        } else if container.contains(.pt), !container.contains(.percent) {
            self = .points(try container.decode(Double.self, forKey: .pt))
        } else {
            throw DecodingError.dataCorrupted(.init(
                codingPath: decoder.codingPath, debugDescription: "Expected percent or pt"
            ))
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .percent(let value): try container.encode(value, forKey: .percent)
        case .points(let value): try container.encode(value, forKey: .pt)
        }
    }
}

enum Position: String, Codable, CaseIterable, Sendable {
    case topLeft = "top_left", topCenter = "top_center", topRight = "top_right"
    case middleLeft = "middle_left", center, middleRight = "middle_right"
    case bottomLeft = "bottom_left", bottomCenter = "bottom_center", bottomRight = "bottom_right"
}

struct FontFace: Decodable, Identifiable, Sendable {
    let postscriptName: String
    let fullName: String
    let embeddable: Bool
    var id: String { postscriptName }
}

struct ProcessRequest: Encodable, Sendable {
    struct Watermark: Encodable, Sendable {
        let text: String
        let fontPostscriptName: String
        let size: WatermarkSize
        let color: String
        let opacityPercent: Int64
        let rotationDeg: Double
        let position: Position
        let offsetXMm: Double
        let offsetYMm: Double
    }

    struct Protection: Encodable, Sendable {
        let ownerPassword: String
    }

    let inputPath: String
    let outputPath: String
    let overwrite: Bool
    let watermark: Watermark
    let protection: Protection
}

// The immutable handle stays alive across calls. The C API permits calls from any thread
// and each invocation owns its input and result storage.
final class PdfStampLibrary: @unchecked Sendable {
    private typealias AbiVersion = @convention(c) () -> UInt32
    private typealias LibraryVersion = @convention(c) () -> UnsafePointer<CChar>?
    private typealias Query = @convention(c) (UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>?) -> Int32
    private typealias Process = @convention(c) (
        UnsafePointer<CChar>?, UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>?
    ) -> Int32
    private typealias FreeString = @convention(c) (UnsafeMutablePointer<CChar>?) -> Void

    private struct Reply {
        let status: Int32
        let bytes: Data?
    }

    private struct Failure: Decodable { let error: ApiIssue }
    private struct Fonts: Decodable { let fonts: [FontFace] }
    private struct Completed: Decodable { let warnings: [LibraryWarning] }

    private let handle: UnsafeMutableRawPointer
    private let queryDefaults: Query
    private let queryFonts: Query
    private let processPDF: Process
    private let freeString: FreeString

    init(bundle: Bundle = .main) throws {
        guard let frameworks = bundle.privateFrameworksPath else {
            throw ApiIssue("LIBRARY_NOT_FOUND", "共通ライブラリが見つかりません。", detail: bundle.bundlePath)
        }
        let path = URL(fileURLWithPath: frameworks).appendingPathComponent("libpdfstamp.dylib").path
        guard let handle = dlopen(path, RTLD_NOW | RTLD_LOCAL) else {
            let detail = Self.loaderDetail(path)
            var information = stat()
            if stat(path, &information) != 0, [ENOENT, ENOTDIR].contains(errno) {
                throw ApiIssue("LIBRARY_NOT_FOUND", "共通ライブラリが見つかりません。", detail: path)
            }
            throw ApiIssue("LIBRARY_LOAD_FAILED", "共通ライブラリを読み込めません。", detail: detail)
        }

        do {
            let abi = try Self.symbol("pdfstamp_abi_version", handle: handle, path: path, as: AbiVersion.self)()
            let version = try Self.symbol(
                "pdfstamp_library_version", handle: handle, path: path, as: LibraryVersion.self
            )().flatMap { String(validatingCString: $0) }
            let expectedVersion = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
            guard abi == 1, let expectedVersion, version == expectedVersion else {
                let detail = [
                    path,
                    "想定する版: ABI 1、ライブラリ \(expectedVersion ?? "不明")",
                    "実際の版: ABI \(abi)、ライブラリ \(version ?? "不明")",
                ].joined(separator: "\n")
                throw ApiIssue("LIBRARY_VERSION_MISMATCH", "共通ライブラリの版が一致しません。", detail: detail)
            }
            queryDefaults = try Self.symbol("pdfstamp_get_defaults", handle: handle, path: path, as: Query.self)
            queryFonts = try Self.symbol("pdfstamp_list_fonts", handle: handle, path: path, as: Query.self)
            processPDF = try Self.symbol("pdfstamp_process", handle: handle, path: path, as: Process.self)
            freeString = try Self.symbol("pdfstamp_free_string", handle: handle, path: path, as: FreeString.self)
            self.handle = handle
        } catch {
            dlclose(handle)
            throw error
        }
    }

    deinit { dlclose(handle) }

    func defaults() throws -> AppDefaults {
        try decode(invoke(queryDefaults), as: AppDefaults.self)
    }

    func fonts() throws -> [FontFace] {
        try decode(invoke(queryFonts), as: Fonts.self).fonts.filter(\.embeddable)
    }

    func process(_ request: ProcessRequest) throws -> [LibraryWarning] {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        let input = String(decoding: try encoder.encode(request), as: UTF8.self)
        let reply = input.withCString { input in
            invoke { processPDF(input, $0) }
        }
        if reply.status != 0 {
            throw failure(reply)
        }
        // The output is already committed when the C status is zero.
        return (try? decode(reply, as: Completed.self).warnings) ?? []
    }

    private func invoke(_ call: (UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>) -> Int32) -> Reply {
        var result: UnsafeMutablePointer<CChar>?
        let status = call(&result)
        guard let result else { return Reply(status: status, bytes: nil) }
        defer { freeString(result) }
        return Reply(status: status, bytes: Data(bytes: result, count: strlen(result)))
    }

    private func decode<T: Decodable>(_ reply: Reply, as type: T.Type) throws -> T {
        guard reply.status == 0 else { throw failure(reply) }
        guard let bytes = reply.bytes, let value = try? decoder().decode(type, from: bytes) else {
            throw ApiIssue.unavailable(reply.status)
        }
        return value
    }

    private func failure(_ reply: Reply) -> ApiIssue {
        guard let bytes = reply.bytes, let response = try? decoder().decode(Failure.self, from: bytes) else {
            return .unavailable(reply.status)
        }
        return response.error
    }

    private func decoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }

    private static func symbol<T>(
        _ name: String, handle: UnsafeMutableRawPointer, path: String, as type: T.Type
    ) throws -> T {
        guard let pointer = dlsym(handle, name) else {
            throw ApiIssue(
                "LIBRARY_LOAD_FAILED", "共通ライブラリを読み込めません。",
                detail: Self.loaderDetail(path)
            )
        }
        return unsafeBitCast(pointer, to: type)
    }

    private static func loaderDetail(_ path: String) -> String {
        guard let error = dlerror() else { return path }
        return "\(path)\n\(String(cString: error))"
    }
}
