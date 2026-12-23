import SwiftUI

/// Settings → Data Sources: brokerage accounts in order, each with its own sign-in. Form sections, shared by the
/// Mac and the iPhone, drawn from the core's list (broker_call.rs).
struct DataSourcesSettings: View {
    @StateVar private var open: String?

    /// The core's rows, a new section at each one with a heading.
    private func sections(_ l: [String: Any]) -> [(heading: String, rows: [[String: Any]])] {
        l.list("sources").reduce(into: []) { out, r in
            if let h = r["heading"] as? String { out.append((h, [])) }
            if !out.isEmpty { out[out.count - 1].rows.append(r) }
        }
    }

    var body: some View {
        let _ = Core.shared.turn("sources")
        let list = RustCore.answer("brokerList")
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
                        Button(W("resetOrder")) { sources("brokerResetOrder") }
                            .buttonStyle(.borderless).font(.caption).textCase(nil)
                    }
                }
            } footer: {
                if i == all.count - 1 { Text(W("data.footer")) }
            }
        }
    }
}

/// A change of the sources, shown at once.
@MainActor private func sources(_ fn: String, _ args: [String: Any] = [:]) {
    RustCore.answer(fn, args)
    Core.shared.turned("sources")
}

private struct BrokerRow: View {
    let row: [String: Any]
    let issues: String
    @Binding var expanded: Bool
    @StateVar private var showHelp = false
    @StateVar private var values: [String: String] = [:]
    @Environment(\.openURL) private var openURL

    private func words(_ k: String) -> String { row.object("texts").text(k) }

    var body: some View {
        let status = row.object("status")
        // Where connecting it stands moves on by itself, under what was typed here.
        let _ = Core.shared.turn("broker/" + row.id)
        let step = RustCore.answer("brokerStep", ["broker": row.id])
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                // Off and disabled until the broker is connected (the gear's Connect or Sign in switches it on).
                Toggle("", isOn: Binding(get: { row.on("enabled") }, set: { sources("brokerSetEnabled", ["broker": row.id, "enabled": $0]) })).labelsHidden()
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
                    arrow("chevron.up", "data.up", -1, row.on("canUp"))
                    arrow("chevron.down", "data.down", 1, row.on("canDown"))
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
                if expanded { setup }
                // Folded, only Reconnect shows: the broker ended the sign-in, the keys are saved.
                ForEach(step.list("buttons").filter { expanded || $0.id == "reconnect" }, id: \.id) { b in
                    Button(b.label, role: b.text("look") == "danger" ? .destructive : nil) {
                        brokerDo(b.id, row.id, openURL, ["values": values]) { expanded = true }
                    }
                    .disabled(step.on("busy"))
                }
                if let label = step["code"] as? String { BrokerCode(broker: row.id, label: label, busy: step.on("busy")) }
                if case let said = step.text("message"), !said.isEmpty {
                    Text(said).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: 360, alignment: .leading)
            .padding(.leading, 30)
        }
        .padding(.vertical, 3)
    }

    private func arrow(_ icon: String, _ word: String, _ delta: Int, _ enabled: Bool) -> some View {
        Button { sources("brokerMove", ["broker": row.id, "delta": delta]) } label: { Image(systemName: icon) }
            .disabled(!enabled).tip(W(word)).accessibilityLabel(W(word))
    }

    /// What it is, then the fields to connect it with.
    @ViewBuilder private var setup: some View {
        Text(row.text("blurb")).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        Text(words("serves")).font(.caption).foregroundStyle(.secondary)
        if !row.on("testedLive") {
            HStack(spacing: 4) {
                Text(W("data.untested"))
                if let u = URL(string: issues) { Link(W("data.reportIssues"), destination: u) }
            }
            .font(.caption).foregroundStyle(Color.warn).fixedSize(horizontal: false, vertical: true)
        }
        ForEach(row.list("fields"), id: \.key) { f in field(f) }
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
            ForEach(row.texts("steps"), id: \.self) { Text($0).fixedSize(horizontal: false, vertical: true) }
            Button(words("devPage")) { if let u = URL(string: row.text("setupUrl")) { openURL(u) } }
            Text(W("data.helpFooter"))
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        .font(.callout)
        .padding(14)
        #if os(iOS)
        // iPhone: a 340 pt popover with its arrow on the trailing edge ran off the left of the screen; a sheet is
        // the native form there. iPad keeps the popover.
        .frame(maxWidth: Platform.isPhone ? .infinity : 340, alignment: .leading)
        .presentationDetents([.medium, .large])
        .presentationCompactAdaptation(Platform.isPhone ? .sheet : .popover)
        #else
        .frame(width: 340)
        #endif
    }
}

/// Settings → Data Sources → FRED: the optional API key (Keychain only; the field never shows a saved key).
struct FREDKeySettings: View {
    @StateVar private var draft = ""
    @StateVar private var status = RustCore.answer("fredStatus")
    @Environment(\.openURL) private var openURL

    /// (FRED is asked whether it takes the key. nil: forgotten.)
    private func set(_ key: String?) { draft = ""; Task { status = await RustCore.later("fredSetKey", ["key": key ?? NSNull()]) } }

    var body: some View {
        Section {
            HStack {
                SecureField(status.text("title"), text: $draft, prompt: Text(status.text("placeholder")))
                    #if os(iOS)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    #endif
                Button(W("save")) { set(draft) }
                if status.on("hasKey") { Button(W("remove"), role: .destructive) { set(nil) } }
            }
            Text(status.text("message")).font(.caption).foregroundStyle(.secondary)
            Button(W("data.fredGet")) { if let u = URL(string: status.text("keyPage")) { openURL(u) } }
                .buttonStyle(.borderless)
        } header: {
            Text(W("data.fred"))
        } footer: {
            Text(status.text("blurb"))
        }
    }
}
