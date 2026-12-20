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
                header("Connected", reset: true)
            }
        }
        Section {
            ForEach(hub.unranked, id: \.self) { b in
                BrokerRow(broker: b, index: nil, count: 0, expanded: open == b) { open = open == b ? nil : b }
            }
        } header: {
            header(ranked.isEmpty ? "Brokers" : "Not connected", reset: ranked.isEmpty)
        } footer: {
            Text("Connected brokers serve quotes, charts and option chains for stocks, ETFs and indices, first to last; Yahoo fills in whatever they don't have. Read-only: Chartizer never places orders. Keys and sign-ins stay in this device's Keychain.\(Platform.isMac ? "" : " Interactive Brokers and moomoo are on the Mac only: their gateway programs run on a computer.")")
        }
        .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in version += 1 }
    }
}

private extension DataSourcesSettings {
    /// A section's title; the first one shown carries "Reset order".
    func header(_ title: String, reset: Bool) -> some View {
        HStack {
            Text(title)
            Spacer()
            if reset {
                Button("Reset order") { BrokerHub.shared.resetSwitches() }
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
                    .tip(connected ? "Use \(broker.title)" : "Connect \(broker.title) to switch it on")
                VStack(alignment: .leading, spacing: 1) {
                    Text(index.map { "\($0 + 1). \(broker.title)" } ?? broker.title).fontWeight(.medium)
                    Text(status.label).font(.caption)
                        .foregroundStyle(status.isConnected ? Color(hex: "#089981") : (status == .notSetUp ? .secondary : Color(hex: "#F23645")))
                }
                Button { showHelp = true } label: { Image(systemName: "info.circle") }
                    .accessibilityLabel("\(broker.title) setup help")
                    .tip("How to get \(broker.title) API access")
                    .popover(isPresented: $showHelp, arrowEdge: .trailing) { help }
                Spacer()
                if let index {
                    Button { move(index, -1) } label: { Image(systemName: "chevron.up") }.disabled(index == 0).tip("Use before the one above")
                    Button { move(index, 1) } label: { Image(systemName: "chevron.down") }.disabled(index == count - 1).tip("Use after the one below")
                }
                // Always the gear; while the setup is open it sits in a highlighted pill.
                Button(action: toggle) {
                    Image(systemName: "gearshape").frame(width: 24, height: 22).selectedHighlight(expanded)
                }
                .tip(expanded ? "Hide \(broker.title) setup" : "Set up \(broker.title)")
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
                    if !broker.testedLive {
                        HStack(spacing: 4) {
                            Text("Not yet tested with a live account.")
                            Link("Report issues on GitHub", destination: URL(string: "https://github.com/icypools/chartizer/issues")!)
                        }
                        .font(.caption).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
                    }
                    BrokerSetup(broker: broker)
                    if status != .notSetUp {
                        Button("Disconnect \(broker.title)", role: .destructive) { hub.disconnect(broker) }.font(.caption)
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
            Text("Connect \(broker.title)").font(.headline)
            ForEach(Array(broker.setupSteps.enumerated()), id: \.offset) { k, step in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text("\(k + 1).").monospacedDigit().foregroundStyle(.secondary)
                    Text(step).fixedSize(horizontal: false, vertical: true)
                }
            }
            Button("Open \(broker.title)'s developer page") { openURL(broker.setupURL) }
            Text("Market data only: Chartizer never places orders. Keys stay in this device's Keychain.")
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

/// The fields and buttons to connect one broker.
private struct BrokerSetup: View {
    let broker: BrokerID
    @Environment(\.openURL) private var openURL
    @StateVar private var a = ""
    @StateVar private var b = ""
    @StateVar private var code = ""
    @StateVar private var flag = false
    @StateVar private var waitingForCode = false
    @StateVar private var busy = false
    @StateVar private var message: String?
    @StateVar private var values: [String: String] = [:]
    @StateVar private var oauthState = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            switch broker {
            case .etrade:
                TextField("Consumer key", text: $a)
                SecureField("Consumer secret", text: $b)
                Toggle("Sandbox keys (test data)", isOn: $flag)
                Button("Sign in at E*TRADE…") {
                    run { let url = try await ETradeClient.startSignIn(consumerKey: a, consumerSecret: b, sandbox: flag)
                          openURL(url); waitingForCode = true
                          return "Sign in on E*TRADE's page, accept, and paste the code it shows." }
                }.disabled(a.isEmpty || b.isEmpty || busy)
                if waitingForCode {
                    TextField("Code from E*TRADE", text: $code)
                    Button("Finish") { run { try await ETradeClient.finishSignIn(verifier: code); waitingForCode = false; return "Connected until midnight Eastern." } }
                        .disabled(code.isEmpty || busy)
                }
            case .schwab:
                TextField("App key", text: $a)
                SecureField("App secret", text: $b)
                Button("Sign in at Schwab…") { openURL(SchwabClient.authorizeURL(appKey: a)); waitingForCode = true }
                    .disabled(a.isEmpty || b.isEmpty)
                if waitingForCode {
                    TextField("Address the browser ended on (https://127.0.0.1/?code=…)", text: $code)
                    Button("Finish") { run { try await SchwabClient.finishSignIn(appKey: a, appSecret: b, pasted: code); waitingForCode = false; return "Connected for 7 days." } }
                        .disabled(code.isEmpty || busy)
                }
            case .tastytrade:
                SecureField("OAuth client secret", text: $a)
                SecureField("Refresh token (from Create Grant)", text: $b)
                Button("Connect") { run { try await TastytradeClient.connect(clientSecret: a, refreshToken: b); return "Connected." } }
                    .disabled(a.isEmpty || b.isEmpty || busy)
            case .tradier:
                SecureField("API access token", text: $a)
                Button("Connect") {
                    var c = BrokerCredentials(); c["token"] = a.trimmingCharacters(in: .whitespacesAndNewlines); c.save(.tradier)
                    BrokerHub.shared.setStatus(.tradier, .connected(until: nil)); message = "Saved."
                }.disabled(a.isEmpty)
            case .ibkr:
                TextField("Gateway address", text: $a, prompt: Text(IBKRClient.defaultGateway))
                Button("Connect") {
                    run {
                        var c = BrokerCredentials(); c["gateway"] = a.isEmpty ? IBKRClient.defaultGateway : a.trimmingCharacters(in: .whitespaces)
                        #if os(macOS)
                        guard let g = c["gateway"] else { return "Enter the gateway's address." }
                        try await IBKRClient.checkSignIn(gateway: g)
                        #endif
                        c.save(.ibkr); BrokerHub.shared.setStatus(.ibkr, .connected(until: nil))
                        return "Connected to the gateway. Keep it running while you use Chartizer."
                    }
                }.disabled(busy)
            case .alpaca:
                TextField("API key ID", text: $a)
                SecureField("Secret key", text: $b)
                Toggle("Paid plan with full market data (SIP)", isOn: $flag)
                Button("Connect") {
                    var c = BrokerCredentials(); c["keyID"] = a.trimmingCharacters(in: .whitespaces); c["secret"] = b.trimmingCharacters(in: .whitespaces)
                    c["feed"] = flag ? "sip" : "iex"; c.save(.alpaca)
                    BrokerHub.shared.setStatus(.alpaca, .connected(until: nil)); message = "Saved."
                }.disabled(a.isEmpty || b.isEmpty)
            case .public, .webull, .tradestation, .moomoo:
                described
            }
            if let message { Text(message).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true) }
        }
        .textFieldStyle(.roundedBorder)
        .frame(maxWidth: 360, alignment: .leading)
    }

    /// A form drawn from the core's description of the broker: its fields, then Connect, or a sign-in in the browser
    /// finished by pasting the address it ends on. The core checks the values and answers the credential to save.
    @ViewBuilder private var described: some View {
        let fields = broker.fields
        ForEach(fields, id: \.self) { f in
            let key = f["key"] ?? ""
            let text = Binding(get: { values[key] ?? "" }, set: { values[key] = $0 })
            let field = Group {
                if f["kind"] == "secret" { SecureField(f["label"] ?? key, text: text) }
                else { TextField(f["label"] ?? key, text: text, prompt: (f["placeholder"] ?? "").isEmpty ? nil : Text(f["placeholder"] ?? "")) }
            }
            #if os(iOS)
            field.textInputAutocapitalization(.never).autocorrectionDisabled()
            #else
            field
            #endif
        }
        if broker.signsInInBrowser {
            Button(broker.connectLabel) {
                run {
                    let r = try await RustBroker.run("brokerSignIn", ["broker": broker.rawValue, "step": "start", "values": values], transport: URLSessionTransport())
                    guard let u = (r["authorizeUrl"] as? String).flatMap(URL.init(string:)) else { return "The sign-in page couldn't be opened." }
                    oauthState = r["state"] as? String ?? ""
                    openURL(u); waitingForCode = true
                    return r["message"] as? String ?? ""
                }
            }.disabled(busy)
            if waitingForCode {
                TextField(broker.codeLabel, text: $code)
                Button("Finish") {
                    run {
                        let r = try await RustBroker.run("brokerSignIn", ["broker": broker.rawValue, "step": "finish", "values": values, "state": oauthState, "pasted": code],
                                                         transport: URLSessionTransport())
                        waitingForCode = false; code = ""
                        return connected(r)
                    }
                }.disabled(code.isEmpty || busy)
            }
        } else {
            Button(broker.connectLabel) {
                run { connected(try await RustBroker.run("brokerSignIn", ["broker": broker.rawValue, "step": "connect", "values": values], transport: URLSessionTransport())) }
            }.disabled(busy)
        }
    }

    /// Saves the credential the core answered (Keychain) and marks the broker connected.
    private func connected(_ r: [String: Any]) -> String {
        var c = BrokerCredentials()
        for (k, v) in (r["credential"] as? [String: String]) ?? [:] { c[k] = v }
        guard !c.values.isEmpty else { return "Nothing was saved." }
        c.save(broker)
        BrokerHub.shared.setStatus(broker, .connected(until: nil))
        values = [:]
        return r["message"] as? String ?? "Connected."
    }

    private func run(_ f: @escaping () async throws -> String) {
        busy = true; message = nil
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
                SecureField(hasKey ? "Key saved" : "FRED API key", text: $draft)
                    #if os(iOS)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    #endif
                Button("Save") { FREDKey.set(draft); draft = ""; hasKey = FREDKey.isSet }
                    .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
                if hasKey {
                    Button("Remove", role: .destructive) { FREDKey.set(""); draft = ""; hasKey = FREDKey.isSet }
                }
            }
            Button("Get a free key from FRED") { if let u = URL(string: page) { openURL(u) } }
                .buttonStyle(.borderless)
        } header: {
            Text("FRED")
        } footer: {
            Text((st["blurb"] as? String ?? "") + " The key stays in this device's Keychain.")
        }
    }
}
