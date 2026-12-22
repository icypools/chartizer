import SwiftUI

// Sign-ins (the core decides everything: how a broker connects, when it has ended a sign-in, which one prompt to show,
// what each answer asks for next). This file only renders it: the steps of a sign-in on its way, the bar at the top of the
// window and the red mark on the chart's source label once the bar was closed. The broker's page opens in the system
// browser; nothing here sees or types a password.

/// A broker's sign-in on its way (the core's `brokerDo`): what to say, and the field for what the broker's page gives back.
@MainActor @Observable
final class BrokerSteps {
    var message = ""
    /// The code field's label; nil: no field.
    var codeLabel: String?
    var code = ""
    private(set) var busy = false

    /// Runs one step and does what its answer says. `form`: shows the broker's form in Settings.
    func run(_ act: String, _ broker: String, values: [String: String] = [:], openURL: OpenURLAction, form: @escaping () -> Void) {
        busy = true
        message = CoreSettings.data(act == "test" ? "testing" : "working")
        Task {
            let r = await BrokerHub.shared.run("brokerDo", ["broker": broker, "act": act, "values": values, "code": code])
            busy = false
            message = r.text("message")
            if let u = r["open"] as? String {
                guard let url = URL(string: u) else { message = CoreSettings.data("noPage"); return }
                openURL(url) { if !$0 { self.message = CoreSettings.data("noPage") } }
            }
            if r["paste"] as? Bool == true { codeLabel = r.text("codeLabel") }
            if r["tick"] as? Bool == true { BrokerHub.shared.tickNow() }
            if r["form"] as? Bool == true { form() }
            if r["done"] as? Bool == true, r["failed"] as? Bool != true { codeLabel = nil; code = "" }
        }
    }
}

/// The code field with Finish, and what the last step said.
struct BrokerStepsView: View {
    let broker: String
    @Bindable var steps: BrokerSteps
    @Environment(\.openURL) private var openURL

    var body: some View {
        if let label = steps.codeLabel {
            HStack {
                TextField(label, text: $steps.code)
                    .textFieldStyle(.roundedBorder)
                    #if os(iOS)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    #endif
                Button(CoreSettings.data("finish")) { steps.run("finish", broker, openURL: openURL) {} }
                    .disabled(steps.code.trimmingCharacters(in: .whitespaces).isEmpty || steps.busy)
            }
        }
        if !steps.message.isEmpty {
            Text(steps.message).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }
}

/// "Reconnect <broker>": the notice while a broker's sign-in has ended (once per end: closed, it stays closed until the
/// broker ends a later one).
struct BrokerPrompt: View {
    let prompt: [String: Any]
    let steps: BrokerSteps
    @Environment(Store.self) private var store
    @Environment(\.openURL) private var openURL

    var body: some View {
        let id = prompt.text("broker")
        NoticeBanner(icon: "person.crop.circle.badge.exclamationmark", closeHelp: W("closeUntilSignIn")) {
            BrokerHub.shared.ask("brokerDismissPrompt", ["broker": id]); store.notices.refreshBroker()
        } content: {
            Text(prompt.text("text")).font(.callout).fixedSize(horizontal: false, vertical: true)
            if steps.codeLabel == nil {
                Button(prompt.text("button")) { steps.run("reconnect", id, openURL: openURL) { store.openDataSources() } }
                    .buttonStyle(.borderedProminent)
                    .disabled(steps.busy)
                    .accessibilityIdentifier("reconnect-\(id)")
            }
            BrokerStepsView(broker: id, steps: steps)
        }
    }
}

extension Store {
    /// Settings → Data Sources.
    func openDataSources() { settingsSection = .data; settingsOpenRequest += 1 }
}

/// The red mark beside the chart's source label once the prompt was closed: "E*TRADE not connected". A click opens
/// Settings → Data Sources, which has Reconnect.
struct BrokerWarning: View {
    @Environment(Store.self) private var store
    @StateVar private var text: String?

    var body: some View {
        Group {
            if let text {
                Button { store.openDataSources() } label: {
                    Label(text, systemImage: "exclamationmark.triangle.fill").labelStyle(.titleAndIcon).lineLimit(1)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.red)
                .tip(W("reconnectHelp"))
                .accessibilityIdentifier("brokerWarning")
            }
        }
        .onAppear(perform: refresh)
        .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in refresh() }
    }

    private func refresh() { text = BrokerHub.shared.ask("brokerPrompt")["warning"] as? String }
}
