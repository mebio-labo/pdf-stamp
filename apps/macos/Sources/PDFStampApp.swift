import SwiftUI

@main
struct PDFStampApp: App {
    @StateObject private var model = PdfStampModel()

    var body: some Scene {
        Window("PDF Stamp", id: "main") {
            ContentView(model: model)
                .frame(minWidth: 600, minHeight: 520)
                .task { await model.start() }
        }
        .defaultSize(width: 720, height: 820)
    }
}
