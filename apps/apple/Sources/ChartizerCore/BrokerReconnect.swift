import SwiftUI

// Sign-ins that end (the core's broker/reconnect.rs decides everything: when a broker has ended a sign-in, which one
// prompt to show, whether it was dismissed, how a reconnect finishes). This file only renders it: a bar at the top of
// the window, the red mark on the chart's source label once the bar was closed, and the Reconnect controls that
// Settings → Data Sources shows too. The broker's page opens in the system
// browser; nothing here sees or types a password.

/// "Reconnect <broker>": the bar over the top of the window while a broker's sign-in has ended (once per end: closed,
/// it stays closed until the broker ends a later one). Also starts the hub's keep-alive.
struct BrokerReconnectPrompt: ViewModifier {
    /// Passed in: the bar sits outside the view the app's environment is set on.
    let store: Store
    @StateVar private var prompt: [String: Any]?
    @StateVar private var open = false

    func body(content: Content) -> some View {
        content
            .task {
                BrokerHub.shared.startKeepAlive()
                Self.fakeEndedIfAsked()
                // The hub posts BrokerHub.changed when a sign-in ends (the keep-alive notices within a minute); the
                // slow check covers a prompt that changes with the clock alone.
                while !Task.isCancelled {
                    refresh()
                    try? await Task.sleep(for: .seconds(60))
                }
            }
            .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in refresh() }
            .overlay(alignment: .top) {
                if let p = prompt, let b = BrokerID(rawValue: p["broker"] as? String ?? "") {
                    bar(p, b)
                }
            }
    }

    private func refresh() {
        let p = BrokerHub.shared.reconnectPrompt()
        if (p?["broker"] as? String) != (prompt?["broker"] as? String) { open = false }
        prompt = p
    }

    private func bar(_ p: [String: Any], _ b: BrokerID) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "person.crop.circle.badge.exclamationmark").foregroundStyle(.orange).font(.title3)
            VStack(alignment: .leading, spacing: 6) {
                Text(p["text"] as? String ?? "").font(.callout).fixedSize(horizontal: false, vertical: true)
                if open {
                    ReconnectControls(broker: b, compact: true).environment(store)
                } else {
                    Button(p["button"] as? String ?? "Reconnect \(b.title)") { open = true }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("reconnect-\(b.rawValue)")
                }
            }
            Spacer(minLength: 0)
            Button { BrokerHub.shared.dismissPrompt(b); refresh() } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                .buttonStyle(.plain)
                .accessibilityLabel("Close")
                .tip("Close until \(b.title) ends a later sign-in (Settings → Data Sources still has Reconnect)")
        }
        .padding(12)
        .frame(maxWidth: 520)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
        .shadow(radius: 6)
        .padding(.horizontal, 12)
        .padding(.top, 8)
    }

    /// Debug hook for captures, in a test copy only (CHARTIZER_DATA_DIR set): CHARTIZER_FAKE_ENDED=<broker id>[:dismissed] hands the
    /// core a dummy credential (dummy values, never saved) whose sign-in the broker ended, so the prompt shows.
    private static func fakeEndedIfAsked() {
        let env = ProcessInfo.processInfo.environment
        guard env["CHARTIZER_DATA_DIR"] != nil, let ask = env["CHARTIZER_FAKE_ENDED"],
              let b = BrokerID(rawValue: ask.replacingOccurrences(of: ":dismissed", with: "")) else { return }
        BrokerHub.shared.prepare()
        var dummy: [String: String] = ["consumerKey": "dummy", "consumerSecret": "dummy", "token": "dummy", "tokenSecret": "dummy",
                                       "appKey": "dummy", "appSecret": "dummy", "refreshToken": "dummy", "clientSecret": "dummy",
                                       "keyID": "dummy", "secret": "dummy", "gateway": "https://localhost:5000", "signInEnded": "1"]
        // "<broker id>:dismissed": the prompt already closed, so the source label's red mark shows instead.
        if ask.hasSuffix(":dismissed") { dummy["reconnectDismissed"] = "1" }
        _ = RustCore.call("brokerHubCredential", ["broker": b.rawValue, "credential": dummy])
        NotificationCenter.default.post(name: BrokerHub.changed, object: nil)
    }
}

/// The red mark beside the chart's source label once the prompt was closed: "E*TRADE not connected". A click opens
/// Settings → Data Sources, which has Reconnect.
struct BrokerWarning: View {
    @Environment(Store.self) private var store
    @StateVar private var text: String?

    var body: some View {
        Group {
            if let text {
                Button { store.settingsSection = .data; store.settingsOpenRequest += 1 } label: {
                    Label(text, systemImage: "exclamationmark.triangle.fill").labelStyle(.titleAndIcon).lineLimit(1)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.red)
                .tip("Open Settings → Data Sources to reconnect")
                .accessibilityIdentifier("brokerWarning")
            }
        }
        .onAppear { text = BrokerHub.shared.disconnectedWarning() }
        .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in text = BrokerHub.shared.disconnectedWarning() }
    }
}

/// Reconnect from the keys already saved: one click opens the broker's page in the browser; then, as the core says,
/// one paste field (E*TRADE's code, Schwab's address: neither hands it back to an app by itself), a wait for the
/// IBKR gateway's sign-in (noticed by itself), or Settings → Data Sources for a new token or keys.
struct ReconnectControls: View {
    let broker: BrokerID
    var compact = false
    @Environment(\.openURL) private var openURL
    @Environment(Store.self) private var store
    @StateVar private var finish: String?
    @StateVar private var codeLabel = ""
    @StateVar private var code = ""
    @StateVar private var busy = false
    @StateVar private var message: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            switch finish ?? "" {
            case "paste":
                HStack {
                    TextField(codeLabel, text: $code)
                        .textFieldStyle(.roundedBorder)
                        #if os(iOS)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        #endif
                    Button(CoreSettings.data("finish")) { finishPaste() }.disabled(code.trimmingCharacters(in: .whitespaces).isEmpty || busy)
                }
            case "form":
                // In Settings already: the broker's gear has the form (the message says so).
                if compact { Button("Open Settings → Data Sources") { store.settingsSection = .data; store.settingsOpenRequest += 1 } }
            default:
                Button(broker.text("reconnect")) { start() }.disabled(busy)
            }
            if let message { Text(message).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true) }
        }
        .frame(maxWidth: 360, alignment: .leading)
        .onAppear { if compact && finish == nil { start() } }
    }

    private func start() {
        busy = true; message = CoreSettings.data("working")
        Task {
            let r = await BrokerHub.shared.beginReconnect(broker)
            busy = false
            if let e = r["error"] as? String { message = e; return }
            if let u = (r["authorizeUrl"] as? String).flatMap(URL.init(string:)) { openURL(u) }
            codeLabel = r["codeLabel"] as? String ?? "Code"
            finish = r["finish"] as? String
            message = r["prompt"] as? String
        }
    }

    private func finishPaste() {
        busy = true; message = CoreSettings.data("working")
        Task {
            let r = await BrokerHub.shared.finishSignIn(broker, code: code)
            let e = r.ok ? nil : r.said
            busy = false
            message = e ?? broker.text("connected")
            if e == nil { code = "" }
        }
    }
}
