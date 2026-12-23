import SwiftUI

/// What the app has to say over the top of the window in front: what happened to the person's files, a compare the core
/// refused, a broker's sign-in that has ended. One for the app, whichever windows are open.
@MainActor @Observable
final class NoticeBoard {
    var files: [String] = []
    var problem: String?
    /// The core's `brokerPrompt`: which broker, what to say; and the mark on the chart's source label once it was closed.
    private(set) var broker: [String: Any]?
    private(set) var warning: String?
    private(set) var steps = BrokerSteps()

    func brokers(_ r: [String: Any]) {
        let p = r["prompt"] as? [String: Any]
        if p?.text("broker") != broker?.text("broker") { steps = BrokerSteps() }
        (broker, warning) = (p, r["warning"] as? String)
    }
}

/// The notices, one under the other, each until it is closed. Banners rather than alerts: nothing is presented (the
/// root view's menus and sheets stay as they were).
struct Notices: View {
    var body: some View {
        let n = Core.shared.notices
        VStack(spacing: 8) {
            if !n.files.isEmpty {
                NoticeBanner { n.files = [] } content: {
                    Text(W("yourFiles")).font(.headline)
                    Text(n.files.joined(separator: "\n\n")).font(.callout).fixedSize(horizontal: false, vertical: true)
                }
            }
            if let p = n.problem {
                NoticeBanner { n.problem = nil } content: { Text(p).font(.callout).fixedSize(horizontal: false, vertical: true) }
            }
            if let p = n.broker { BrokerPrompt(prompt: p, steps: n.steps) }
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
    }
}

struct NoticeBanner<Content: View>: View {
    var icon = "exclamationmark.triangle.fill"
    var closeHelp = W("close")
    let close: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: icon).foregroundStyle(Color.warn)
            VStack(alignment: .leading, spacing: 6) { content }
            Spacer(minLength: 0)
            Button(action: close) { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                .buttonStyle(.plain)
                .accessibilityLabel(W("close"))
                .tip(closeHelp)
        }
        .padding(12)
        .frame(maxWidth: 520)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
        .shadow(radius: 6)
    }
}
