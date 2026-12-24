import SwiftUI

/// A date you can type (in the region's order or ISO), pick from a calendar that opens on the field's month, or set from
/// quick dates: the core's row of it and what a change means (date_presets.rs). Return or leaving the field commits; text
/// that isn't a date is shown in red and the date stays as it was. On iPhone: the system's compact picker with the quick
/// dates.
struct DateField: View {
    let row: [String: Any]
    /// The new date, in Unix seconds.
    let set: (Double) -> Void

    @StateVar private var text = ""
    @StateVar private var invalid = false
    @StateVar private var calendar = false
    @FocusState private var focused: Bool

    private var time: Bool { row.on("time") }
    private var date: Date { Date(timeIntervalSince1970: row.number("value")) }
    /// The region's dates with the person's clock (Settings → Time Format).
    private var locale: Locale {
        var l = Locale.Components(locale: .current)
        l.hourCycle = row.on("clock12") ? .oneToTwelve : .zeroToTwentyThree
        return Locale(components: l)
    }

    var body: some View {
        HStack(spacing: 6) {
            #if os(macOS)
            TextField("", text: $text, prompt: Text(W(time ? "dateTimeHint" : "dateHint")))
                .textFieldStyle(.roundedBorder)
                .frame(width: time ? 170 : 120)
                .multilineTextAlignment(.trailing)
                .focused($focused)
                .foregroundStyle(invalid ? Color.red : Color.primary)
                .onSubmit(commit)
                .onChange(of: focused) { _, f in if !f { commit() } }
                .onChange(of: text) { _, _ in invalid = false }
                // ↑ / ↓ step a day (an hour with time) while typing.
                .onKeyPress(keys: [.upArrow, .downArrow]) { k in
                    change(["text": text, "dayFirst": Self.dayFirst(), "step": k.key == .upArrow ? 1 : -1]); return .handled
                }
                .help(invalid ? W("notADate") : W("typeDate"))
            Button { calendar.toggle() } label: { Image(systemName: "calendar") }
                .buttonStyle(.borderless)
                .help(W("calendar"))
                .popover(isPresented: $calendar, arrowEdge: .bottom) {
                    VStack(alignment: .leading, spacing: 8) {
                        picker.datePickerStyle(.graphical)
                        HStack(spacing: 6) {
                            quick("short").buttonStyle(.bordered).controlSize(.small)
                        }
                    }
                    .padding(12)
                }
            #else
            picker
            #endif
            Menu { quick("title") } label: { Image(systemName: "clock.arrow.circlepath") }
                .borderlessMenu()
                #if os(macOS)
                .fixedSize()
                #endif
                .help(W("quickDates"))
        }
        .onChange(of: [row.number("value"), row.on("clock12") ? 1 : 0], initial: true) { if !focused { show(date) } }
    }

    private var picker: some View {
        let first = (row["min"] as? Double).map(Date.init(timeIntervalSince1970:)) ?? .distantPast
        return DatePicker("", selection: Binding(get: { date }, set: { change(["to": $0.timeIntervalSince1970]) }),
                          in: first...Date(timeIntervalSince1970: row.number("max")), displayedComponents: time ? [.date, .hourAndMinute] : [.date])
            .labelsHidden().environment(\.locale, locale)
    }

    private func quick(_ label: String) -> some View {
        ForEach(RustCore.answer("datePresets").list("r"), id: \.title) { p in Button(p.text(label)) { change(["to": p.number("date")]) } }
    }

    private func change(_ what: [String: Any]) {
        let r = RustCore.answer("dateChange", what.merging(["row": row]) { a, _ in a })
        guard r["value"] != nil else { return invalid = true }
        set(r.number("value"))
        show(Date(timeIntervalSince1970: r.number("value")))
    }

    private func commit() {
        if text.isEmpty { show(date) } else if text != format(date) { change(["text": text, "dayFirst": Self.dayFirst()]) }
    }

    /// As the system writes it.
    private func show(_ d: Date) {
        text = format(d)
        invalid = false
    }
    private func format(_ d: Date) -> String {
        let f = DateFormatter()
        f.locale = locale
        f.dateStyle = .medium
        f.timeStyle = time ? .short : .none
        return f.string(from: d)
    }

    /// Whether 3/4 is 3 April in the region.
    static func dayFirst(_ locale: Locale = .current) -> Bool {
        let order = DateFormatter.dateFormat(fromTemplate: "yMd", options: 0, locale: locale) ?? ""
        return order.first != "y" && (order.firstIndex(of: "d") ?? order.endIndex) < (order.firstIndex(of: "M") ?? order.endIndex)
    }
}
