import SwiftUI

/// Settings → Data Sources: brokerage accounts in order, each with its own sign-in. Form sections, shared by the
/// Mac and the iPhone, drawn from the core's list (broker_call.rs).
struct DataSourcesSettings: View {
    @Environment(Store.self) private var store
    @StateVar private var version = 0
    @StateVar private var open: String?

    /// The core's rows, a new section at each one with a heading.
    private func sections(_ l: [String: Any]) -> [(heading: String, rows: [[String: Any]])] {
        l.list("sources").reduce(into: []) { out, r in
            if let h = r["heading"] as? String { out.append((h, [])) }
            if !out.isEmpty { out[out.count - 1].rows.append(r) }
        }
    }

    var body: some View {
        let _ = version
        let list = BrokerHub.shared.ask("brokerList")
        let all = sections(list)
        ForEach(Array(all.enumerated()), id: \.element.heading) { i, s in
            Section {
                ForEach(s.rows, id: \.id) { r in
                    BrokerRow(row: r, issues: list.text("issuesUrl"), expanded: Binding(get: { open == r.id }, set: { open = $0 ? r.id : nil }))
                }
            } header: {
                // The first one shown carries "Reset Order".
                HStack {
                    Text(s.heading)
                    Spacer()
                    if i == 0 {
                        Button(CoreSettings.data("resetOrder")) { store.noteUserChange(); BrokerHub.shared.ask("brokerResetOrder") }
                            .buttonStyle(.borderless).font(.caption).textCase(nil)
                    }
                }
            } footer: {
                if i == all.count - 1 { Text(CoreSettings.data("footer")) }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in version += 1 }
    }
}

private extension Dictionary where Key == String, Value == Any {
    var id: String { text("id") }
    var key: String { text("key") }
    func on(_ k: String) -> Bool { self[k] as? Bool == true }
}

private struct BrokerRow: View {
    @Environment(Store.self) private var store
    let row: [String: Any]
    let issues: String
    @Binding var expanded: Bool
    @StateVar private var showHelp = false
    @StateVar private var steps = BrokerSteps()
    @StateVar private var values: [String: String] = [:]
    /// Why the switch went back.
    @StateVar private var refused: String?
    @Environment(\.openURL) private var openURL

    private func words(_ k: String) -> String { (row["texts"] as? [String: Any])?.text(k) ?? "" }
    private func act(_ a: String) {
        steps.run(a, row.id, values: a == "connect" ? values : [:], openURL: openURL) { expanded = true }
    }

    var body: some View {
        let status = row["status"] as? [String: Any] ?? [:]
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                // Off and disabled until the broker is connected (the gear's Connect or Sign in switches it on).
                Toggle("", isOn: Binding(get: { row.on("enabled") }, set: { on in store.noteUserChange(); refused = BrokerHub.shared.ask("brokerSetEnabled", ["broker": row.id, "enabled": on])["problem"] as? String })).labelsHidden()
                    .disabled(!row.on("switchable"))
                    .tip(words(row.on("switchable") ? "use" : "connectFirst"))
                VStack(alignment: .leading, spacing: 1) {
                    Text(row.text("name")).fontWeight(.medium)
                    Text(status.text("label")).font(.caption)
                        .foregroundStyle(status.text("tone") == "good" ? Color.up : status.text("tone") == "bad" ? Color.down : .secondary)
                }
                Button { showHelp = true } label: { Image(systemName: "info.circle") }
                    .accessibilityLabel(words("helpLabel"))
                    .tip(words("helpTip"))
                    .popover(isPresented: $showHelp, arrowEdge: .trailing) { help }
                Spacer()
                if row["position"] is Int {
                    arrow("chevron.up", "up", -1, row.on("canUp"))
                    arrow("chevron.down", "down", 1, row.on("canDown"))
                }
                if row.on("available") {
                    // Always the gear; while the setup is open it sits in a highlighted pill.
                    Button { expanded.toggle() } label: {
                        Image(systemName: "gearshape").frame(width: 24, height: 22).selectedHighlight(expanded)
                    }
                    .tip(words(expanded ? "hideSetUp" : "setUp"))
                    .accessibilityLabel(words(expanded ? "hideSetUp" : "setUp"))
                    .accessibilityAddTraits(expanded ? .isSelected : [])
                }
            }
            .buttonStyle(.borderless)
            VStack(alignment: .leading, spacing: 6) {
                if let refused { Text(refused).font(.caption).foregroundStyle(Color.down) }
                // Connected before, the broker ended the sign-in: Reconnect with the keys already saved.
                if row.on("reconnect") { Button(row.text("reconnectLabel")) { act("reconnect") }.disabled(steps.busy) }
                if expanded { setup }
                if expanded || row.on("reconnect") { BrokerStepsView(broker: row.id, steps: steps) }
                if expanded && row.on("setUp") {
                    Button(words("disconnect"), role: .destructive) { act("disconnect") }.font(.caption)
                }
            }
            .frame(maxWidth: 360, alignment: .leading)
            .padding(.leading, 30)
        }
        .padding(.vertical, 3)
        .onAppear { if row.on("signingIn") { steps.codeLabel = row.text("codeLabel") } }
    }

    private func arrow(_ icon: String, _ word: String, _ delta: Int, _ enabled: Bool) -> some View {
        Button { store.noteUserChange(); BrokerHub.shared.ask("brokerMove", ["broker": row.id, "delta": delta]) } label: { Image(systemName: icon) }
            .disabled(!enabled).tip(CoreSettings.data(word)).accessibilityLabel(CoreSettings.data(word))
    }

    /// What it is, then the fields and buttons to connect it.
    @ViewBuilder private var setup: some View {
        let fields = row.list("fields")
        Text(row.text("blurb")).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        Text(words("serves")).font(.caption).foregroundStyle(.secondary)
        if !row.on("testedLive") {
            HStack(spacing: 4) {
                Text(CoreSettings.data("untested"))
                if let u = URL(string: issues) { Link(CoreSettings.data("reportIssues"), destination: u) }
            }
            .font(.caption).foregroundStyle(Color.warn).fixedSize(horizontal: false, vertical: true)
        }
        ForEach(fields, id: \.key) { f in field(f) }
        HStack {
            Button(row.text("connectLabel")) { act("connect") }.disabled(steps.busy)
            if row.on("setUp") { Button(CoreSettings.data("test")) { act("test") }.disabled(steps.busy) }
        }
    }

    @ViewBuilder private func field(_ f: [String: Any]) -> some View {
        let key = f.text("key"), label = f.text("label"), hint = f.text("placeholder")
        let text = Binding(get: { values[key] ?? "" }, set: { values[key] = $0 })
        let input = Group {
            switch f.text("kind") {
            case "toggle": Toggle(label, isOn: Binding(get: { values[key] == "1" }, set: { values[key] = $0 ? "1" : "" }))
            case "secret": SecureField(label, text: text)
            default: TextField(label, text: text, prompt: hint.isEmpty ? nil : Text(hint))
            }
        }
        .textFieldStyle(.roundedBorder)
        #if os(iOS)
        input.textInputAutocapitalization(.never).autocorrectionDisabled()
        #else
        input
        #endif
    }

    /// The ⓘ popover: how to get API access, step by step.
    private var help: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(words("helpTitle")).font(.headline)
            ForEach(row["steps"] as? [String] ?? [], id: \.self) { Text($0).fixedSize(horizontal: false, vertical: true) }
            Button(words("devPage")) { if let u = URL(string: row.text("setupUrl")) { openURL(u) } }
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
}

/// Settings → Data Sources → FRED: the optional API key (Keychain only; the field never shows a saved key).
struct FREDKeySettings: View {
    @StateVar private var draft = ""
    @StateVar private var status = BrokerHub.shared.ask("fredStatus")
    @Environment(\.openURL) private var openURL

    private func set(_ key: String) { status = BrokerHub.shared.ask("fredSetKey", ["key": key]); draft = "" }

    var body: some View {
        Section {
            HStack {
                SecureField(status.text("title"), text: $draft, prompt: Text(status.text("placeholder")))
                    #if os(iOS)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    #endif
                Button(CoreSettings.data("save")) { set(draft) }
                    .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
                if status["hasKey"] as? Bool == true {
                    Button(CoreSettings.data("remove"), role: .destructive) { set("") }
                }
            }
            Text(status.text("message")).font(.caption).foregroundStyle(.secondary)
            Button(CoreSettings.data("fredGet")) { if let u = URL(string: status.text("keyPage")) { openURL(u) } }
                .buttonStyle(.borderless)
        } header: {
            Text(CoreSettings.data("fred"))
        } footer: {
            Text(status.text("blurb"))
        }
    }
}
