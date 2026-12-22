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

/// "Reconnect <broker>": the bar over the top of the window while a broker's sign-in has ended (once per end: closed,
/// it stays closed until the broker ends a later one). Also starts the keep-alive.
struct BrokerReconnectPrompt: ViewModifier {
    /// Passed in: the bar sits outside the view the app's environment is set on.
    let store: Store
    @StateVar private var prompt: [String: Any]?
    @StateVar private var steps = BrokerSteps()
    @Environment(\.openURL) private var openURL

    func body(content: Content) -> some View {
        content
            .task {
                BrokerHub.shared.startKeepAlive()
                // BrokerHub.changed says when a sign-in ends; the slow check covers a prompt that changes with the clock
                // alone.
                while !Task.isCancelled {
                    refresh()
                    try? await Task.sleep(for: .seconds(60))
                }
            }
            .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in refresh() }
            .overlay(alignment: .top) { if let prompt { bar(prompt) } }
    }

    private func refresh() {
        let p = BrokerHub.shared.ask("brokerPrompt")["prompt"] as? [String: Any]
        if p?.text("broker") != prompt?.text("broker") { steps = BrokerSteps() }
        prompt = p
    }

    private func bar(_ p: [String: Any]) -> some View {
        let id = p.text("broker")
        return HStack(alignment: .top, spacing: 10) {
            Image(systemName: "person.crop.circle.badge.exclamationmark").foregroundStyle(.orange).font(.title3)
            VStack(alignment: .leading, spacing: 6) {
                Text(p.text("text")).font(.callout).fixedSize(horizontal: false, vertical: true)
                if steps.codeLabel == nil {
                    Button(p.text("button")) { steps.run("reconnect", id, openURL: openURL) { store.openDataSources() } }
                        .buttonStyle(.borderedProminent)
                        .disabled(steps.busy)
                        .accessibilityIdentifier("reconnect-\(id)")
                }
                BrokerStepsView(broker: id, steps: steps)
            }
            Spacer(minLength: 0)
            Button { BrokerHub.shared.ask("brokerDismissPrompt", ["broker": id]); refresh() } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                .buttonStyle(.plain)
                .accessibilityLabel(W("close"))
                .tip(W("closeUntilSignIn"))
        }
        .padding(12)
        .frame(maxWidth: 520)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
        .shadow(radius: 6)
        .padding(.horizontal, 12)
        .padding(.top, 8)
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
