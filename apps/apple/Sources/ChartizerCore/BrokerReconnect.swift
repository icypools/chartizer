import SwiftUI

// Sign-ins (the core decides everything: how a broker connects, where that stands, when it has ended a sign-in, which one
// prompt to show). This file only renders it: the bar at the top of the window and the red mark on the chart's source label
// once the bar was closed. The broker's page opens in the system browser; nothing here sees or types a password.

/// One step of connecting a broker (the core's `brokerDo`), and what it leaves to the app: a page to open in the browser, or
/// the broker's `form` to show.
@MainActor func brokerDo(_ act: String, _ broker: String, _ openURL: OpenURLAction, _ more: [String: Any] = [:], form: @escaping () -> Void) {
    Task {
        let r = await RustCore.later("brokerDo", more.merging(["broker": broker, "act": act]) { a, _ in a })
        if r.on("form") { form() }
        guard let page = r["open"] as? String else { return }
        let failed = { _ = RustCore.answer("brokerDo", ["broker": broker, "act": "noPage"]) }
        guard let url = URL(string: page) else { return failed() }
        openURL(url) { if !$0 { failed() } }
    }
}

/// The field for what the broker's page gives back, with Finish.
struct BrokerCode: View {
    let broker: String, label: String, busy: Bool
    @StateVar private var code = ""
    @Environment(\.openURL) private var openURL

    var body: some View {
        HStack {
            TextField(label, text: $code)
                .textFieldStyle(.roundedBorder)
                #if os(iOS)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                #endif
            Button(W("data.finish")) { brokerDo("finish", broker, openURL, ["code": code]) {} }.disabled(busy)
        }
    }
}

/// "Reconnect <broker>": the notice while a broker's sign-in has ended (once per end: closed, it stays closed until the
/// broker ends a later one).
struct BrokerPrompt: View {
    let prompt: [String: Any]
    @Environment(\.openURL) private var openURL

    var body: some View {
        let id = prompt.text("broker"), busy = prompt.on("busy")
        NoticeBanner(icon: "person.crop.circle.badge.exclamationmark", closeHelp: W("closeUntilSignIn")) {
            RustCore.answer("brokerDismissPrompt", ["broker": id])
        } content: {
            Text(prompt.text("text")).font(.callout).fixedSize(horizontal: false, vertical: true)
            if let button = prompt["button"] as? String {
                Button(button) { brokerDo("reconnect", id, openURL) { Core.shared.front.run("settings:data") } }
                    .buttonStyle(.borderedProminent)
                    .disabled(busy)
                    .accessibilityIdentifier("reconnect-\(id)")
            }
            if let label = prompt["code"] as? String { BrokerCode(broker: id, label: label, busy: busy).id(id) }
        }
    }
}

/// The red mark beside the chart's source label once the prompt was closed: "E*TRADE not connected". A click opens
/// Settings → Data Sources, which has Reconnect.
struct BrokerWarning: View {
    let text: String?
    var body: some View {
        if let text {
            Button { Core.shared.front.run("settings:data") } label: {
                Label(text, systemImage: "exclamationmark.triangle.fill").labelStyle(.titleAndIcon).lineLimit(1)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.red)
            .tip(W("reconnectHelp"))
            .accessibilityIdentifier("brokerWarning")
        }
    }
}
