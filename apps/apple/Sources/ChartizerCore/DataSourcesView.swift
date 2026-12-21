import SwiftUI

/// Settings → Data Sources: brokerage accounts in order, each with its own sign-in. A Form section, shared by the
/// Mac and the iPhone.
struct DataSourcesSettings: View {
    @Environment(Store.self) private var store
    @StateVar private var version = 0
    @StateVar private var open: BrokerID?

    var body: some View {
        let _ = version
        let hub = BrokerHub.shared
        let ranked = hub.ranked
        // Two sections: the brokers you have set up, ranked (first to last is the order they serve in), then the rest.
        if !ranked.isEmpty {
            Section {
                ForEach(Array(ranked.enumerated()), id: \.element) { i, b in
                    BrokerRow(broker: b, index: i, count: ranked.count, expanded: open == b) { open = open == b ? nil : b }
                }
            } header: {
                header(CoreSettings.data("connected"), reset: true)
            }
        }
        Section {
            ForEach(hub.unranked, id: \.self) { b in
                BrokerRow(broker: b, index: nil, count: 0, expanded: open == b) { open = open == b ? nil : b }
            }
        } header: {
            header(CoreSettings.data(ranked.isEmpty ? "brokers" : "notConnected"), reset: ranked.isEmpty)
        } footer: {
            Text(CoreSettings.data("footer"))
        }
        .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in version += 1 }
    }
}

private extension DataSourcesSettings {
    /// A section's title; the first one shown carries "Reset Order".
    func header(_ title: String, reset: Bool) -> some View {
        HStack {
            Text(title)
            Spacer()
            if reset {
                Button(CoreSettings.data("resetOrder")) { BrokerHub.shared.resetSwitches() }
                    .buttonStyle(.borderless).font(.caption).textCase(nil)
            }
        }
    }
}

private struct BrokerRow: View {
    let broker: BrokerID
    /// Its rank in the "Connected" section; nil in "Not connected" (no number, no arrows).
    let index: Int?
    let count: Int
    let expanded: Bool
    let toggle: () -> Void
    @StateVar private var showHelp = false
    @Environment(\.openURL) private var openURL

    var body: some View {
        let hub = BrokerHub.shared
        let status = hub.status(broker)
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                // Off and disabled until the broker is connected (the gear's Connect or Sign in switches it on).
                let connected = hub.isConnected(broker)
                Toggle("", isOn: Binding(get: { hub.isOn(broker) }, set: { on in hub.setOn(broker, on) })).labelsHidden()
                    .disabled(!connected)
                    .tip(broker.text(connected ? "use" : "connectFirst"))
                VStack(alignment: .leading, spacing: 1) {
                    Text(index.map { "\($0 + 1). \(broker.title)" } ?? broker.title).fontWeight(.medium)
                    Text(status.label).font(.caption)
                        .foregroundStyle(status.isConnected ? Color(hex: "#089981") : (status == .notSetUp ? .secondary : Color(hex: "#F23645")))
                }
                Button { showHelp = true } label: { Image(systemName: "info.circle") }
                    .accessibilityLabel(broker.text("helpLabel"))
                    .tip(broker.text("helpTip"))
                    .popover(isPresented: $showHelp, arrowEdge: .trailing) { help }
                Spacer()
                if let index {
                    Button { move(index, -1) } label: { Image(systemName: "chevron.up") }.disabled(index == 0).tip(CoreSettings.data("up")).accessibilityLabel(CoreSettings.data("up"))
                    Button { move(index, 1) } label: { Image(systemName: "chevron.down") }.disabled(index == count - 1).tip(CoreSettings.data("down")).accessibilityLabel(CoreSettings.data("down"))
                }
                // Always the gear; while the setup is open it sits in a highlighted pill.
                Button(action: toggle) {
                    Image(systemName: "gearshape").frame(width: 24, height: 22).selectedHighlight(expanded)
                }
                .tip(broker.text(expanded ? "hideSetUp" : "setUp"))
                .accessibilityLabel(broker.text(expanded ? "hideSetUp" : "setUp"))
                .accessibilityAddTraits(expanded ? .isSelected : [])
            }
            .buttonStyle(.borderless)
            // Connected before, the broker ended the sign-in: Reconnect with the keys already saved (the core's
            // broker/reconnect.rs; the same controls as the bar at the top of the window).
            if case .needsSignIn = status {
                ReconnectControls(broker: broker).padding(.leading, 30)
            }
            if expanded {
                VStack(alignment: .leading, spacing: 6) {
                    Text(broker.blurb).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    Text(broker.text("serves")).font(.caption).foregroundStyle(.secondary)
                    if !broker.testedLive {
                        HStack(spacing: 4) {
                            Text(CoreSettings.data("untested"))
                            Link(CoreSettings.data("reportIssues"), destination: URL(string: "https://github.com/icypools/chartizer/issues")!)
                        }
                        .font(.caption).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
                    }
                    BrokerSetup(broker: broker, isSetUp: status != .notSetUp)
                    if status != .notSetUp {
                        Button(broker.text("disconnect"), role: .destructive) { hub.disconnect(broker) }.font(.caption)
                    }
                }
                .padding(.leading, 30)
            }
        }
        .padding(.vertical, 3)
    }

    /// The ⓘ popover: how to get API access, step by step.
    private var help: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(broker.text("helpTitle")).font(.headline)
            ForEach(Array(broker.setupSteps.enumerated()), id: \.offset) { k, step in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text("\(k + 1).").monospacedDigit().foregroundStyle(.secondary)
                    Text(step).fixedSize(horizontal: false, vertical: true)
                }
            }
            Button(broker.text("devPage")) { openURL(broker.setupURL) }
            Text(CoreSettings.data("helpFooter"))
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        .font(.callout)
        .padding(14)
        #if os(iOS)
        // iPhone: a 340 pt popover with its arrow on the trailing edge ran off the left of the screen; a sheet is
        // the native form there. iPad keeps the popover.
        .frame(maxWidth: Platform.phoneIdiom ? .infinity : 340, alignment: .leading)
        .presentationDetents([.medium, .large])
        .presentationCompactAdaptation(Platform.phoneIdiom ? .sheet : .popover)
        #else
        .frame(width: 340)
        #endif
    }

    /// Swaps with its neighbour in "Connected", within the full order (the other brokers keep their place).
    private func move(_ index: Int, _ d: Int) {
        var o = BrokerHub.shared.order
        let shown = BrokerHub.shared.ranked
        let j = index + d
        guard shown.indices.contains(j), let a = o.firstIndex(of: shown[index]), let b = o.firstIndex(of: shown[j]) else { return }
        o.swapAt(a, b)
        BrokerHub.shared.order = o
    }
}

/// The fields and buttons to connect one broker, drawn from the core's description of it (its fields, button and
/// texts): Connect, or a sign-in in the browser finished by pasting what the broker's page gives.
private struct BrokerSetup: View {
    let broker: BrokerID
    let isSetUp: Bool
    @Environment(\.openURL) private var openURL
    @StateVar private var code = ""
    @StateVar private var waitingForCode = false
    @StateVar private var busy = false
    @StateVar private var message: String?
    @StateVar private var values: [String: String] = [:]
    @StateVar private var oauthState = ""

    private func value(_ k: String) -> String { (values[k] ?? "").trimmingCharacters(in: .whitespacesAndNewlines) }
    /// A field that has to be filled in is empty.
    private var incomplete: Bool { broker.fields.contains { $0["required"] == "1" && value($0["key"] ?? "").isEmpty } }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(broker.fields, id: \.self) { f in field(f) }
            HStack {
                Button(broker.connectLabel) { run(connect) }.disabled(incomplete || busy)
                if isSetUp {
                    Button(CoreSettings.data("test")) { run(test, saying: CoreSettings.data("testing")) }.disabled(busy)
                }
            }
            if waitingForCode {
                TextField(broker.codeLabel, text: $code)
                Button(CoreSettings.data("finish")) { run(finish) }.disabled(code.isEmpty || busy)
            }
            if let message { Text(message).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true) }
        }
        .textFieldStyle(.roundedBorder)
        .frame(maxWidth: 360, alignment: .leading)
    }

    @ViewBuilder private func field(_ f: [String: String]) -> some View {
        let key = f["key"] ?? "", label = f["label"] ?? key, hint = f["placeholder"] ?? ""
        let text = Binding(get: { values[key] ?? "" }, set: { values[key] = $0 })
        let input = Group {
            switch f["kind"] {
            case "toggle": Toggle(label, isOn: Binding(get: { values[key] == "1" }, set: { values[key] = $0 ? "1" : "" }))
            case "secret": SecureField(label, text: text)
            default: TextField(label, text: text, prompt: hint.isEmpty ? nil : Text(hint))
            }
        }
        #if os(iOS)
        input.textInputAutocapitalization(.never).autocorrectionDisabled()
        #else
        input
        #endif
    }

    /// Connect, or the first half of a browser sign-in. The answer is the line shown under the form.
    private func connect() async throws -> String {
        switch broker {
        case .etrade:
            openURL(try await ETradeClient.startSignIn(consumerKey: value("consumerKey"), consumerSecret: value("consumerSecret"), sandbox: values["sandbox"] == "1"))
            waitingForCode = true
            return broker.text("prompt")
        case .schwab:
            openURL(SchwabClient.authorizeURL(appKey: value("appKey"))); waitingForCode = true
            return broker.text("prompt")
        case .tastytrade:
            try await TastytradeClient.connect(clientSecret: value("clientSecret"), refreshToken: value("refreshToken"))
        case .tradier:
            save(["token": value("token")])
        case .alpaca:
            save(["keyID": value("keyID"), "secret": value("secret"), "feed": values["feed"] == "1" ? "sip" : "iex"])
        case .ibkr:
            let g = value("gateway").isEmpty ? IBKRClient.defaultGateway : value("gateway")
            #if os(macOS)
            try await IBKRClient.checkSignIn(gateway: g)
            #endif
            save(["gateway": g])
        case .public, .webull, .tradestation, .moomoo:
            // The core checks the values and answers the credential to save, or the page to sign in on.
            guard broker.signsInInBrowser else { return connected(try await signIn("connect")) }
            let r = try await signIn("start")
            guard let u = (r["authorizeUrl"] as? String).flatMap(URL.init(string:)) else { return CoreSettings.data("noPage") }
            oauthState = r["state"] as? String ?? ""
            openURL(u); waitingForCode = true
            return r["message"] as? String ?? ""
        }
        return broker.text("connected")
    }

    /// One quote through the broker, and what the core says about it.
    private func test() async throws -> String {
        guard let c = RustBrokerClient(broker, credentials: .load(broker), transport: URLSessionTransport()) else { throw BrokerError.notConnected }
        return try await c.test()
    }

    /// The second half of a browser sign-in: the pasted code or address.
    private func finish() async throws -> String {
        var said = broker.text("connected")
        switch broker {
        case .etrade: try await ETradeClient.finishSignIn(verifier: code)
        case .schwab: try await SchwabClient.finishSignIn(appKey: value("appKey"), appSecret: value("appSecret"), pasted: code)
        default: said = connected(try await signIn("finish"))
        }
        waitingForCode = false; code = ""
        return said
    }

    private func signIn(_ step: String) async throws -> [String: Any] {
        try await RustBroker.run("brokerSignIn", ["broker": broker.rawValue, "step": step, "values": values, "state": oauthState, "pasted": code],
                                 transport: URLSessionTransport())
    }

    private func save(_ v: [String: String]) {
        var c = BrokerCredentials()
        for (k, x) in v { c[k] = x }
        c.save(broker)
        BrokerHub.shared.setStatus(broker, .connected(until: nil))
    }

    /// Saves the credential the core answered (Keychain) and marks the broker connected.
    private func connected(_ r: [String: Any]) -> String {
        guard let c = r["credential"] as? [String: String], !c.isEmpty else { return CoreSettings.data("nothingSaved") }
        save(c)
        values = [:]
        return r["message"] as? String ?? broker.text("connected")
    }

    private func run(_ f: @escaping () async throws -> String, saying: String? = nil) {
        busy = true; message = saying
        Task {
            do { message = try await f() } catch { message = error.localizedDescription }
            busy = false
        }
    }
}

/// The chart's source label, bottom left of the chart, always shown: one rule for every symbol, the core's
/// (chartizer_data::source): "Yahoo · pre-market", "E*TRADE · after hours · Yahoo history" (the live quote's source,
/// the freshest, and the session that source reports; the history's source when it differs), a crypto symbol's
/// exchange market or an index name's market in use, which keep their Feed menu to pick the source.
struct SourceLabel: View {
    let symbol: String
    var body: some View {
        if SymbolMap.cryptoProduct(symbol) != nil { CryptoFeedLabel(symbol: symbol) }
        else if IndexCFD.family(symbol) != nil { IndexFeedLabel(symbol: symbol) }
        else { SourceText(symbol: symbol) }
    }

    /// The core's text for `symbol` (nil for a formula or a portfolio).
    static func text(_ symbol: String) -> String? { BrokerHub.shared.label(symbol) }
}

/// The label's text for a routed symbol, refreshed whenever what served it changes (BrokerHub.changed follows the
/// core's served-by record, which every routed poll updates).
private struct SourceText: View {
    let symbol: String
    @StateVar private var text: String?
    var body: some View {
        // Never an empty pill: before the first refresh (the state is filled on appear) the text is read here.
        Group { if let t = text ?? SourceLabel.text(symbol), !t.isEmpty { Text(t).lineLimit(1).truncationMode(.middle) } }
            .onAppear { text = SourceLabel.text(symbol) }
            .onChange(of: symbol) { _, s in text = SourceLabel.text(s) }
            .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in text = SourceLabel.text(symbol) }
    }
}

/// Settings → Data Sources → FRED: the optional API key (Keychain only; the field never shows a saved key).
struct FREDKeySettings: View {
    @StateVar private var draft = ""
    @StateVar private var hasKey = FREDKey.isSet
    @Environment(\.openURL) private var openURL

    var body: some View {
        let st: [String: Any] = FREDKey.status
        let page: String = st["keyPage"] as? String ?? "https://fredaccount.stlouisfed.org/apikeys"
        Section {
            HStack {
                SecureField(CoreSettings.data(hasKey ? "fredHave" : "fredKey"), text: $draft)
                    #if os(iOS)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    #endif
                Button(CoreSettings.data("save")) { FREDKey.set(draft); draft = ""; hasKey = FREDKey.isSet }
                    .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
                if hasKey {
                    Button(CoreSettings.data("remove"), role: .destructive) { FREDKey.set(""); draft = ""; hasKey = FREDKey.isSet }
                }
            }
            Button(CoreSettings.data("fredGet")) { if let u = URL(string: page) { openURL(u) } }
                .buttonStyle(.borderless)
        } header: {
            Text(CoreSettings.data("fred"))
        } footer: {
            Text(st["blurb"] as? String ?? "")
        }
    }
}
