import Foundation

/// Visual order of what's drawn on the price chart, back to front. Keys: "volume", "price", "ma" (the moving
/// averages), "st:<study id>" (an overlay indicator), "cmp:<symbol>" (a compare), "drawings". Only keys the user has
/// moved are stored; anything else takes its shipped place. Indicator panes hold one indicator each, so order only
/// matters on the price chart. The rules are the Rust core's (core/chartizer-core/src/layers.rs, which also orders
/// the core's draw list); these are wrappers, memoized because the chart asks on every frame.
enum LayerMove: String, CaseIterable, Identifiable {
    case front, forward, backward, back
    var id: String { rawValue }
    var title: String {
        switch self {
        case .front: "Bring to Front"
        case .forward: "Bring Forward"
        case .backward: "Send Backward"
        case .back: "Send to Back"
        }
    }
    var icon: String {
        switch self {
        case .front: "square.3.layers.3d.top.filled"
        case .forward: "square.2.layers.3d.top.filled"
        case .backward: "square.2.layers.3d.bottom.filled"
        case .back: "square.3.layers.3d.bottom.filled"
        }
    }
}

enum Layers {
    /// The inputs of the last `present` / `resolve` call and its answer (one entry each: a chart redraws with the same
    /// ones until something changes).
    private struct Memo<K: Equatable> {
        var key: K?
        var value: [String] = []
    }
    private struct PresentKey: Equatable { let ids: [UUID]; let kinds: [StudyKind]; let averages: Bool; let volume: Bool; let compares: [String] }
    private struct ResolveKey: Equatable { let order: [String]; let present: [String]; let ids: [UUID]; let kinds: [StudyKind] }
    private static let lock = NSLock()
    nonisolated(unsafe) private static var presentMemo = Memo<PresentKey>()
    nonisolated(unsafe) private static var resolveMemo = Memo<ResolveKey>()

    /// The keys present on a chart, in shipped order (volume, volume profiles, price, averages, other overlays,
    /// compares, drawings); the volume only while the Volume indicator is on.
    static func present(studies: [Study], hasAverages: Bool, hasVolume: Bool = true, compares: [String]) -> [String] {
        let k = PresentKey(ids: studies.map(\.id), kinds: studies.map(\.kind), averages: hasAverages, volume: hasVolume, compares: compares)
        lock.lock(); defer { lock.unlock() }
        if presentMemo.key == k { return presentMemo.value }
        let v = RustCore.layersPresent(studies: studies, hasAverages: hasAverages, hasVolume: hasVolume, compares: compares) ?? []
        presentMemo = Memo(key: k, value: v)
        return v
    }

    /// The present keys back to front: the stored order first, then each key the user hasn't moved placed after
    /// the last key ranked at or below it.
    static func resolve(_ order: [String], present: [String], studies: [Study]) -> [String] {
        let k = ResolveKey(order: order, present: present, ids: studies.map(\.id), kinds: studies.map(\.kind))
        lock.lock(); defer { lock.unlock() }
        if resolveMemo.key == k { return resolveMemo.value }
        let v = RustCore.layersResolve(order, present: present, studies: studies) ?? present
        resolveMemo = Memo(key: k, value: v)
        return v
    }

    /// The order after moving `key`, or nil when it can't move that way.
    static func moved(_ order: [String], key: String, _ move: LayerMove, present: [String], studies: [Study]) -> [String]? {
        RustCore.layersMoved(order, key: key, move.rawValue, present: present, studies: studies) ?? nil
    }

    /// Whether `key` can move that way (for disabling menu items).
    static func canMove(_ order: [String], key: String, _ move: LayerMove, present: [String], studies: [Study]) -> Bool {
        moved(order, key: key, move, present: present, studies: studies) != nil
    }

    /// A key's name for people and agents.
    static func title(_ key: String, studies: [Study]) -> String {
        RustCore.layerTitle(key, studies: studies) ?? key
    }
}
