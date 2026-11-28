import AppKit
import SwiftUI
import UniformTypeIdentifiers

// Select the property wrapper explicitly when an SDK also declares a State macro.
private typealias ViewState<Value> = SwiftUI.State<Value>

struct ContentView: View {
    @ObservedObject var model: PdfStampModel
    @ViewState private var dropTarget = false
    @ViewState private var showFonts = false
    @ViewState private var fontSearch = ""

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { scroll in
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        inputSection
                        if let defaults = model.defaults {
                            watermarkSection(defaults.limits)
                            protectionSection
                        }
                        if let result = model.result {
                            resultSection(result)
                                .id("result")
                                .onAppear { scroll.scrollTo("result", anchor: .bottom) }
                        }
                    }
                    .frame(maxWidth: 690)
                    .padding(20)
                    .frame(maxWidth: .infinity)
                }
            }
            Divider()
            HStack {
                if model.isRunning {
                    ProgressView().controlSize(.small)
                    Text("処理中…")
                }
                Spacer()
                Button("実行…") { Task { await model.run() } }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!model.canRun)
                    .accessibilityIdentifier("run")
            }
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
        }
    }

    private var inputSection: some View {
        SectionCard(title: "入力PDF", icon: "doc") {
            HStack(spacing: 12) {
                if let input = model.input {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(input.lastPathComponent)
                            .font(.body.weight(.medium))
                        Text(input.path)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                            .textSelection(.enabled)
                            .accessibilityIdentifier("input-path")
                    }
                } else {
                    Text("PDF をここにドロップ")
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 12)
                Button("選択…") { Task { await model.chooseInput() } }
                    .accessibilityIdentifier("choose-input")
            }
            .padding(10)
            .frame(minHeight: 52)
            .background(
                inputBackground,
                in: RoundedRectangle(cornerRadius: 7)
            )
            .overlay {
                RoundedRectangle(cornerRadius: 7)
                    .strokeBorder(
                        dropTarget ? Color.accentColor : Color.secondary.opacity(0.25),
                        style: StrokeStyle(lineWidth: 1, dash: model.input == nil ? [4, 4] : [])
                    )
                    .allowsHitTesting(false)
            }
            .onDrop(of: [UTType.fileURL], isTargeted: $dropTarget) { model.drop($0) }
        }
        .disabled(model.isRunning || model.hasPanel)
    }

    private var inputBackground: Color {
        if dropTarget { return .accentColor.opacity(0.12) }
        if model.hasError(["input_path"]) { return .red.opacity(0.12) }
        return Color(nsColor: .windowBackgroundColor)
    }

    private func watermarkSection(_ limits: AppDefaults.Limits) -> some View {
        SectionCard(title: "透かし", icon: "textformat") {
            row("文字列", keys: ["watermark.text"]) {
                TextField("", text: $model.text)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel("透かしの文字列")
                    .accessibilityHint("最大 \(limits.textMaxChars) 文字")
                    .accessibilityIdentifier("watermark-text")
            }
            row("フォント", keys: ["watermark.font_postscript_name"]) {
                fonts
            }
            row("大きさ", keys: ["watermark.size.percent", "watermark.size.pt"]) {
                VStack(alignment: .leading, spacing: 7) {
                    Picker("大きさの指定方法", selection: Binding(
                        get: { model.sizeMode }, set: { model.setSizeMode($0) }
                    )) {
                        ForEach(PdfStampModel.SizeMode.allCases, id: \.self) { mode in
                            Text(mode.label).tag(mode)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .accessibilityIdentifier("size-mode")
                    NumberControl(
                        label: "大きさ", value: $model.size,
                        bounds: model.sizeMode == .percent ? limits.sizePercent : limits.sizePt,
                        unit: model.sizeMode == .percent ? "%" : "pt",
                        sliderStep: model.sizeMode == .percent ? 1 : nil,
                        identifier: "size"
                    )
                    if model.sizeMode == .percent {
                        Text("100% はページに収まる最大の大きさです。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            row("色", keys: ["watermark.color"]) {
                ColorPicker("透かしの色", selection: $model.color, supportsOpacity: false)
                    .labelsHidden()
                    .accessibilityIdentifier("watermark-color")
            }
            row("不透明度", keys: ["watermark.opacity_percent"]) {
                NumberControl(
                    label: "不透明度", value: $model.opacity, bounds: limits.opacityPercent,
                    unit: "%", sliderStep: 1, identifier: "opacity"
                )
            }
            row("回転角度", keys: ["watermark.rotation_deg"]) {
                NumberControl(
                    label: "回転角度", value: $model.rotation, bounds: limits.rotationDeg,
                    unit: "度", sliderStep: 1, identifier: "rotation"
                )
            }
            row("配置位置", keys: ["watermark.position"]) {
                PositionControl(selection: $model.position)
            }
            row("横オフセット", keys: ["watermark.offset_x_mm"]) {
                NumberControl(
                    label: "横オフセット", value: $model.offsetX, bounds: limits.offsetMm,
                    unit: "mm", identifier: "offset-x"
                )
            }
            row("縦オフセット", keys: ["watermark.offset_y_mm"]) {
                NumberControl(
                    label: "縦オフセット", value: $model.offsetY, bounds: limits.offsetMm,
                    unit: "mm", identifier: "offset-y"
                )
            }
        }
        .disabled(model.isRunning || model.hasPanel)
    }

    @ViewBuilder
    private var fonts: some View {
        switch model.fontState {
        case .loading:
            HStack {
                ProgressView().controlSize(.small)
                Text("読み込み中")
            }
            .accessibilityIdentifier("font-loading")
        case .unavailable:
            EmptyView()
        case .failed(let issue):
            IssueView(issue: issue)
        case .ready(let fonts):
            if fonts.isEmpty {
                Text("使用できるフォントがありません")
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("font-empty")
            } else {
                Button {
                    fontSearch = ""
                    showFonts.toggle()
                } label: {
                    HStack {
                        Text(model.selectedFont?.fullName ?? "フォントを選択…")
                            .lineLimit(1)
                        Spacer(minLength: 8)
                        Image(systemName: "chevron.down").font(.caption)
                    }
                }
                .accessibilityIdentifier("choose-font")
                .popover(isPresented: $showFonts, arrowEdge: .bottom) {
                    fontChooser(fonts)
                }
            }
        }
    }

    private func fontChooser(_ fonts: [FontFace]) -> some View {
        let filtered = fontSearch.isEmpty ? fonts : fonts.filter {
            $0.fullName.localizedStandardContains(fontSearch)
                || $0.postscriptName.localizedStandardContains(fontSearch)
        }
        return VStack(alignment: .leading, spacing: 8) {
            TextField("フォントを検索", text: $fontSearch)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("font-search")
                .padding(.horizontal, 10)
            if filtered.isEmpty {
                Text("一致するフォントがありません")
                    .foregroundStyle(.secondary)
                    .padding(10)
                Spacer()
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 2) {
                        ForEach(filtered) { font in
                            Button {
                                model.selectFont(font)
                                showFonts = false
                            } label: {
                                Text(font.fullName)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 4)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("font-\(font.postscriptName)")
                        }
                    }
                    .padding(.horizontal, 6)
                }
            }
        }
        .padding(.top, 10)
        .frame(width: 350, height: 290)
    }

    private var protectionSection: some View {
        SectionCard(title: "保護", icon: "lock") {
            row("権限パスワード", keys: ["protection.owner_password"]) {
                SecureField("", text: $model.password)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel("権限パスワード")
                    .accessibilityIdentifier("password")
            }
            row("パスワード（確認）", highlight: model.passwordsDiffer) {
                SecureField("", text: $model.confirmation)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel("権限パスワード（確認）")
                    .accessibilityIdentifier("confirmation")
            }
            if model.passwordsDiffer {
                Text("パスワードが一致しません。")
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
        .disabled(model.isRunning || model.hasPanel)
    }

    private func resultSection(_ result: PdfStampModel.ResultState) -> some View {
        SectionCard(title: "結果", icon: "checkmark.circle") {
            switch result {
            case .completed(let output, let warnings):
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 5) {
                        Label("完了しました", systemImage: "checkmark")
                            .font(.body.weight(.semibold))
                            .accessibilityIdentifier("completed")
                        Text(output.path)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                    Spacer(minLength: 12)
                    Button("Finder で表示") {
                        NSWorkspace.shared.activateFileViewerSelecting([output])
                    }
                }
                ForEach(warnings.indices, id: \.self) { index in
                    Label(warnings[index].message, systemImage: "exclamationmark.triangle")
                }
            case .failed(let issue):
                IssueView(issue: issue)
            }
        }
    }

    private func row<Content: View>(
        _ label: String, keys: [String] = [], highlight: Bool = false,
        @ViewBuilder content: () -> Content
    ) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Text(label)
                .frame(width: 128, alignment: .leading)
                .padding(.top, 3)
            content()
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .background(
            (highlight || model.hasError(keys)) ? Color.red.opacity(0.12) : Color.clear,
            in: RoundedRectangle(cornerRadius: 6)
        )
    }
}

private struct SectionCard<Content: View>: View {
    let title: String
    let icon: String
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(title, systemImage: icon)
                .font(.headline)
                .accessibilityAddTraits(.isHeader)
                .padding(.bottom, 4)
            content
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 11))
    }
}

private struct NumberControl: View {
    let label: String
    @Binding var value: String
    let bounds: AppDefaults.Bounds
    let unit: String
    var sliderStep: Double?
    let identifier: String

    var body: some View {
        HStack(spacing: 8) {
            if let sliderStep, let range = bounds.range {
                Slider(value: Binding(
                    get: {
                        let number = Double(value) ?? range.lowerBound
                        return number.isFinite ? min(range.upperBound, max(range.lowerBound, number)) : range.lowerBound
                    },
                    set: { value = PdfStampModel.numberText($0) }
                ), in: range, step: sliderStep) {
                    Text(label)
                }
                .labelsHidden()
                .accessibilityIdentifier(identifier + "-slider")
            }
            TextField(label, text: $value)
                .labelsHidden()
                .textFieldStyle(.roundedBorder)
                .monospacedDigit()
                .multilineTextAlignment(.trailing)
                .frame(width: 75)
                .accessibilityHint("\(PdfStampModel.numberText(bounds.min)) から \(PdfStampModel.numberText(bounds.max)) \(unit)")
                .accessibilityIdentifier(identifier)
            Text(unit)
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(width: 23, alignment: .leading)
        }
    }
}

private struct PositionControl: View {
    @Binding var selection: Position
    private let columns = Array(repeating: GridItem(.fixed(33), spacing: 4), count: 3)

    var body: some View {
        HStack(spacing: 12) {
            LazyVGrid(columns: columns, spacing: 4) {
                ForEach(Position.allCases, id: \.self) { position in
                    Button {
                        selection = position
                    } label: {
                        Image(systemName: position.symbol)
                            .frame(width: 33, height: 25)
                            .foregroundStyle(selection == position ? Color.white : Color.primary)
                            .background(
                                selection == position ? Color.accentColor : Color.secondary.opacity(0.11),
                                in: RoundedRectangle(cornerRadius: 5)
                            )
                    }
                    .buttonStyle(.plain)
                    .help(position.label)
                    .accessibilityLabel(position.label)
                    .accessibilityAddTraits(selection == position ? .isSelected : [])
                    .accessibilityIdentifier("position-" + position.rawValue)
                }
            }
            .frame(width: 107)
            Text(selection.label)
                .foregroundStyle(.secondary)
                .font(.caption)
        }
    }
}

private extension Position {
    var label: String {
        switch self {
        case .topLeft: "左上"
        case .topCenter: "上中央"
        case .topRight: "右上"
        case .middleLeft: "左中央"
        case .center: "中央"
        case .middleRight: "右中央"
        case .bottomLeft: "左下"
        case .bottomCenter: "下中央"
        case .bottomRight: "右下"
        }
    }

    var symbol: String {
        switch self {
        case .topLeft: "arrow.up.left"
        case .topCenter: "arrow.up"
        case .topRight: "arrow.up.right"
        case .middleLeft: "arrow.left"
        case .center: "circle.fill"
        case .middleRight: "arrow.right"
        case .bottomLeft: "arrow.down.left"
        case .bottomCenter: "arrow.down"
        case .bottomRight: "arrow.down.right"
        }
    }
}

private struct IssueView: View {
    let issue: ApiIssue

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(issue.message, systemImage: "exclamationmark.circle")
                .foregroundStyle(.red)
            if let fields = issue.fields, !fields.isEmpty {
                ForEach(fields.indices, id: \.self) { index in
                    let field = fields[index]
                    Text("\(label(field.key))  \(field.reason)")
                }
            } else {
                DisclosureGroup("詳細") {
                    Text([issue.code, issue.detail].compactMap { $0 }.joined(separator: "\n"))
                        .font(.caption)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .accessibilityIdentifier("issue-" + issue.code)
    }

    private func label(_ key: String) -> String {
        switch key {
        case "input_path": "入力PDF"
        case "output_path": "出力先"
        case "watermark.text": "文字列"
        case "watermark.font_postscript_name": "フォント"
        case "watermark.size.percent", "watermark.size.pt": "大きさ"
        case "watermark.color": "色"
        case "watermark.opacity_percent": "不透明度"
        case "watermark.rotation_deg": "回転角度"
        case "watermark.position": "配置位置"
        case "watermark.offset_x_mm": "横オフセット"
        case "watermark.offset_y_mm": "縦オフセット"
        case "protection.owner_password": "権限パスワード"
        default: key
        }
    }
}
