import SwiftUI

/// Supported Brulion UI locales matching `blood/packages/brulion_ui_state/i18n.blood`.
public enum BrulionLocale: String, CaseIterable, Identifiable, Sendable {
    case en
    case pl
    case de

    public var id: String { rawValue }

    public var nativeLabel: String {
        switch self {
        case .en: return "English"
        case .pl: return "Polski"
        case .de: return "Deutsch"
        }
    }
}

/// Normative Nocny 2 (dark) and Papier 2 (light) color palette & layout constants
/// derived directly from `contracts/design-tokens.v1.json` and `DESIGN.md`.
public struct BrulionPalette: Sendable {
    public let surfaceName: String
    public let isDark: Bool
    public let bgHex: UInt32
    public let bgRailHex: UInt32
    public let bgPaneHex: UInt32
    public let fgHex: UInt32
    public let accentHex: UInt32
    public let bg: Color
    public let bgRail: Color
    public let bgPane: Color
    public let bgSunken: Color
    public let bgElevated: Color
    public let border: Color
    public let fg: Color
    public let fgMuted: Color
    public let fgFaint: Color
    public let accent: Color
    public let accentOn: Color
    public let agent: Color
    public let danger: Color
    public let warning: Color
    public let success: Color
    public let info: Color
    public let focusRing: Color

    public static let nocny2 = BrulionPalette(
        surfaceName: "nocny2",
        isDark: true,
        bgHex: 0x000000,
        bgRailHex: 0x08080a,
        bgPaneHex: 0x0e0e11,
        fgHex: 0xededf0,
        accentHex: 0xff7a66,
        bg: Color(hex: 0x000000),
        bgRail: Color(hex: 0x08080a),
        bgPane: Color(hex: 0x0e0e11),
        bgSunken: Color(hex: 0x141417),
        bgElevated: Color(hex: 0x1c1c20),
        border: Color(hex: 0x26262b),
        fg: Color(hex: 0xededf0),
        fgMuted: Color(hex: 0xa9a9b1),
        fgFaint: Color(hex: 0x94949c),
        accent: Color(hex: 0xff7a66),
        accentOn: Color(hex: 0x1a0703),
        agent: Color(hex: 0xb9a2ff),
        danger: Color(hex: 0xff5d7a),
        warning: Color(hex: 0xf2b33d),
        success: Color(hex: 0x7fd1a8),
        info: Color(hex: 0x86b7ff),
        focusRing: Color(hex: 0x9fc3e6)
    )

    public static let papier2 = BrulionPalette(
        surfaceName: "papier2",
        isDark: false,
        bgHex: 0xfbfcfd,
        bgRailHex: 0xe9ecf0,
        bgPaneHex: 0xf0f2f5,
        fgHex: 0x1f2430,
        accentHex: 0xb8461c,
        bg: Color(hex: 0xfbfcfd),
        bgRail: Color(hex: 0xe9ecf0),
        bgPane: Color(hex: 0xf0f2f5),
        bgSunken: Color(hex: 0xf0f2f5),
        bgElevated: Color(hex: 0xffffff),
        border: Color(hex: 0xd8dde4),
        fg: Color(hex: 0x1f2430),
        fgMuted: Color(hex: 0x4c5361),
        fgFaint: Color(hex: 0x5b616e),
        accent: Color(hex: 0xb8461c),
        accentOn: Color(hex: 0xffffff),
        agent: Color(hex: 0x5f3fc9),
        danger: Color(hex: 0xc01f43),
        warning: Color(hex: 0x7d5000),
        success: Color(hex: 0x1b7046),
        info: Color(hex: 0x2a5fc0),
        focusRing: Color(hex: 0x2f6fd0)
    )
}

public enum BrulionLayoutMetrics {
    public static let railWidth: CGFloat = 56
    public static let railExpandedWidth: CGFloat = 212
    public static let treeWidth: CGFloat = 248
    public static let inspectorWidth: CGFloat = 300
    public static let tabsHeight: CGFloat = 36
    public static let statusbarHeight: CGFloat = 26
    public static let bottomPillHeight: CGFloat = 60
    public static let bottomPillHorizontalMargin: CGFloat = 12
    public static let measureMaxWidth: CGFloat = 680
    public static let phoneMaxExclusive: CGFloat = 600
    public static let tabletMaxExclusive: CGFloat = 900
    /// HIG / WCAG minimum touch target on iOS & touch surfaces (`>= 44pt`).
    public static let minTouchTarget: CGFloat = 44
    public static let comfortableTouchTarget: CGFloat = 48
}

public extension Color {
    init(hex: UInt32, alpha: Double = 1.0) {
        let r = Double((hex >> 16) & 0xff) / 255.0
        let g = Double((hex >> 8) & 0xff) / 255.0
        let b = Double(hex & 0xff) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: alpha)
    }
}
