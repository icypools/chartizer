import Foundation

/// Something the core describes as JSON and the Store only keeps and hands back: an indicator, a moving average, a
/// drawing, a chart's look. Its fields, their meaning and their defaults are the core's (records.rs, theme.rs).
struct CoreRecord: Codable, Hashable, Sendable, Identifiable {
    enum Field: Codable, Hashable, Sendable {
        case none, flag(Bool), number(Double), text(String), list([Field]), fields([String: Field])

        init(from d: Decoder) throws {
            let c = try d.singleValueContainer()
            if c.decodeNil() { self = .none }
            else if let v = try? c.decode(Bool.self) { self = .flag(v) }
            else if let v = try? c.decode(Double.self) { self = .number(v) }
            else if let v = try? c.decode(String.self) { self = .text(v) }
            else if let v = try? c.decode([Field].self) { self = .list(v) }
            else { self = .fields(try c.decode([String: Field].self)) }
        }
        func encode(to e: Encoder) throws {
            var c = e.singleValueContainer()
            switch self {
            case .none: try c.encodeNil()
            case .flag(let v): try c.encode(v)
            case .number(let v): try c.encode(v)
            case .text(let v): try c.encode(v)
            case .list(let v): try c.encode(v)
            case .fields(let v): try c.encode(v)
            }
        }
    }
    private var fields: [String: Field]

    init(from d: Decoder) throws { fields = try d.singleValueContainer().decode([String: Field].self) }
    func encode(to e: Encoder) throws { var c = e.singleValueContainer(); try c.encode(fields) }
    init?(_ v: Any?) {
        guard let v, JSONSerialization.isValidJSONObject(v), let d = try? JSONSerialization.data(withJSONObject: v),
              let r = try? JSONDecoder().decode(CoreRecord.self, from: d) else { return nil }
        self = r
    }

    func text(_ k: String) -> String { if case .text(let v)? = fields[k] { v } else { "" } }
    func number(_ k: String) -> Double? { if case .number(let v)? = fields[k] { v } else { nil } }
    mutating func set(_ k: String, _ v: Double?) { fields[k] = v.map(Field.number) }
    var id: String { text("id") }
    var kind: String { text("kind") }
}
