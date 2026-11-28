import AppKit
import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class PdfStampModel: ObservableObject {
    enum SizeMode: String, CaseIterable {
        case percent, points
        var label: String {
            switch self {
            case .percent: "ページに合わせる（%）"
            case .points: "文字サイズ（pt）"
            }
        }
    }

    enum FontState {
        case loading, unavailable
        case ready([FontFace])
        case failed(ApiIssue)
    }

    enum ResultState {
        case completed(URL, [LibraryWarning])
        case failed(ApiIssue)
    }

    @Published private(set) var defaults: AppDefaults?
    @Published private(set) var fontState: FontState = .loading
    @Published private(set) var input: URL?
    @Published private(set) var selectedFont: FontFace?
    @Published private(set) var isRunning = false
    @Published private(set) var hasPanel = false
    @Published private(set) var result: ResultState?
    @Published var text = ""
    @Published var sizeMode: SizeMode = .percent
    @Published var size = ""
    @Published var color = Color.clear
    @Published var opacity = ""
    @Published var rotation = ""
    @Published var position: Position = .center
    @Published var offsetX = ""
    @Published var offsetY = ""
    @Published var password = ""
    @Published var confirmation = ""

    private var library: PdfStampLibrary?
    private var started = false

    var passwordsDiffer: Bool { password != confirmation }
    var canRun: Bool {
        !isRunning && !hasPanel && library != nil && defaults != nil
            && input != nil && selectedFont != nil && !passwordsDiffer
    }

    func start() async {
        guard !started else { return }
        started = true
        do {
            let (library, defaults) = try await Task.detached(priority: .userInitiated) {
                let library = try PdfStampLibrary()
                return (library, try library.defaults())
            }.value
            try apply(defaults)
            self.library = library
            do {
                let fonts = try await Task.detached(priority: .userInitiated) { try library.fonts() }.value
                fontState = .ready(fonts)
            } catch {
                fontState = .failed((error as? ApiIssue) ?? .unavailable(0))
            }
        } catch {
            fontState = .unavailable
            result = .failed((error as? ApiIssue) ?? .unavailable(0))
        }
    }

    private func apply(_ settings: AppDefaults) throws {
        let watermark = settings.watermark
        guard let initialColor = Self.color(from: watermark.color) else { throw ApiIssue.unavailable(0) }
        switch watermark.size {
        case .percent(let value):
            sizeMode = .percent
            size = String(value)
        case .points(let value):
            sizeMode = .points
            size = Self.numberText(value)
        }
        color = initialColor
        opacity = String(watermark.opacityPercent)
        rotation = Self.numberText(watermark.rotationDeg)
        position = watermark.position
        offsetX = Self.numberText(watermark.offsetXMm)
        offsetY = Self.numberText(watermark.offsetYMm)
        defaults = settings
    }

    func setSizeMode(_ mode: SizeMode) {
        guard let defaults, mode != sizeMode else { return }
        sizeMode = mode
        switch mode {
        case .percent:
            if case .percent(let value) = defaults.watermark.size {
                size = String(value)
            } else {
                size = Self.numberText(defaults.limits.sizePercent.max)
            }
        case .points:
            size = Self.numberText(defaults.sizePtInitial)
        }
    }

    func selectFont(_ font: FontFace) {
        guard !isRunning, !hasPanel else { return }
        selectedFont = font
    }

    func chooseInput() async {
        guard !isRunning, !hasPanel else { return }
        hasPanel = true
        defer { hasPanel = false }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.pdf]
        panel.allowsOtherFileTypes = false
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.directoryURL = input?.deletingLastPathComponent()
        if await show(panel) == .OK, let url = panel.url {
            acceptInput(url)
        }
    }

    func drop(_ providers: [NSItemProvider]) -> Bool {
        let identifier = UTType.fileURL.identifier
        guard !isRunning, !hasPanel, providers.count == 1,
              providers[0].hasItemConformingToTypeIdentifier(identifier) else { return false }
        _ = providers[0].loadDataRepresentation(forTypeIdentifier: identifier) { data, _ in
            guard let data, let url = URL(dataRepresentation: data, relativeTo: nil) else { return }
            Task { @MainActor in
                guard !self.isRunning, !self.hasPanel else { return }
                self.acceptInput(url)
            }
        }
        return true
    }

    private func acceptInput(_ url: URL) {
        guard url.isFileURL, url.pathExtension.lowercased() == "pdf",
              (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == false else { return }
        input = url
    }

    func run() async {
        guard canRun, let library, let input, let selectedFont else { return }
        let watermark: ProcessRequest.Watermark
        do {
            watermark = try watermarkRequest(font: selectedFont)
        } catch {
            result = .failed((error as? ApiIssue) ?? .unavailable(0))
            return
        }

        hasPanel = true
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.pdf]
        panel.allowsOtherFileTypes = false
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        panel.directoryURL = input.deletingLastPathComponent()
        panel.nameFieldStringValue = input.deletingPathExtension().lastPathComponent + "_stamped.pdf"
        let choice = await show(panel)
        hasPanel = false
        guard choice == .OK, let output = panel.url else { return }

        // The save panel has already asked about replacement. lstat also counts dangling links.
        let overwrite = output.withUnsafeFileSystemRepresentation { path in
            guard let path else { return false }
            var information = stat()
            return lstat(path, &information) == 0
        }
        let request = ProcessRequest(
            inputPath: input.path, outputPath: output.path, overwrite: overwrite,
            watermark: watermark, protection: .init(ownerPassword: password)
        )
        isRunning = true
        result = nil
        defer { isRunning = false }
        do {
            let warnings = try await Task.detached(priority: .userInitiated) { try library.process(request) }.value
            result = .completed(output, warnings)
        } catch {
            result = .failed((error as? ApiIssue) ?? .unavailable(0))
        }
    }

    private func show(_ panel: NSSavePanel) async -> NSApplication.ModalResponse {
        if let window = NSApp.keyWindow {
            return await panel.beginSheetModal(for: window)
        }
        return await panel.begin()
    }

    func hasError(_ keys: [String]) -> Bool {
        guard case .failed(let issue) = result else { return false }
        return issue.fields?.contains { keys.contains($0.key) } ?? false
    }

    private func watermarkRequest(font: FontFace) throws -> ProcessRequest.Watermark {
        var fields: [FieldIssue] = []
        func number<T>(
            _ source: String, _ key: String, read: (String) -> T?
        ) -> T? {
            if let value = read(source.trimmingCharacters(in: .whitespaces)) { return value }
            fields.append(.init(key: key, reason: "数値の形式を確認してください。"))
            return nil
        }
        let sizeValue: WatermarkSize?
        switch sizeMode {
        case .percent: sizeValue = number(size, "watermark.size.percent", read: { Int64($0) }).map(WatermarkSize.percent)
        case .points: sizeValue = number(size, "watermark.size.pt", read: Self.finiteNumber).map(WatermarkSize.points)
        }
        let opacity = number(opacity, "watermark.opacity_percent", read: { Int64($0) })
        let rotation = number(rotation, "watermark.rotation_deg", read: Self.finiteNumber)
        let x = number(offsetX, "watermark.offset_x_mm", read: Self.finiteNumber)
        let y = number(offsetY, "watermark.offset_y_mm", read: Self.finiteNumber)
        let hex = Self.hex(from: color)
        if hex == nil { fields.append(.init(key: "watermark.color", reason: "RGB の色を選択してください。")) }
        guard let sizeValue, let opacity, let rotation, let x, let y, let hex else {
            throw ApiIssue("INVALID_ARGUMENTS", "入力の形式を確認してください。", fields: fields)
        }
        return .init(
            text: text, fontPostscriptName: font.postscriptName, size: sizeValue, color: hex,
            opacityPercent: opacity, rotationDeg: rotation, position: position,
            offsetXMm: x, offsetYMm: y
        )
    }

    static func numberText(_ number: Double) -> String {
        let text = String(number)
        return text.hasSuffix(".0") ? String(text.dropLast(2)) : text
    }

    private static func finiteNumber(_ text: String) -> Double? {
        guard let number = Double(text), number.isFinite else { return nil }
        return number
    }

    private static func color(from hex: String) -> Color? {
        guard hex.count == 7, hex.first == "#", let rgb = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        return Color(
            .sRGB, red: Double((rgb >> 16) & 255) / 255, green: Double((rgb >> 8) & 255) / 255,
            blue: Double(rgb & 255) / 255, opacity: 1
        )
    }

    private static func hex(from color: Color) -> String? {
        guard let rgb = NSColor(color).usingColorSpace(.sRGB) else { return nil }
        let components = [rgb.redComponent, rgb.greenComponent, rgb.blueComponent]
        guard components.allSatisfy(\.isFinite) else { return nil }
        let bytes = components.map { Int((min(1, max(0, $0)) * 255).rounded()) }
        return "#" + bytes.map { String(format: "%02X", $0) }.joined()
    }
}
