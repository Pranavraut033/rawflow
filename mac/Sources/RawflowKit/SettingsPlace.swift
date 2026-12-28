// SPDX-License-Identifier: GPL-3.0-or-later
// Where things stand in Settings (S15 §5.2b): the tabs, and the rows a link from another page can lead to.

public enum SettingsTab: CaseIterable, Sendable {
    case general, editing, library, accounts, extras, about

    public var title: String {
        switch self {
        case .general: "General"
        case .editing: "Editing"
        case .library: "Library"
        case .accounts: "Accounts"
        case .extras: "Extras"
        case .about: "About"
        }
    }

    /// The SF Symbol of its tab.
    public var symbol: String {
        switch self {
        case .general: "gearshape"
        case .editing: "slider.horizontal.3"
        case .library: "photo.on.rectangle"
        case .accounts: "cloud"
        case .extras: "shippingbox"
        case .about: "info.circle"
        }
    }
}

public enum SettingsRow: Hashable, Sendable {
    case importPage
    /// The places a backup can go, under "More places".
    case accounts
    case googlePhotos
    /// An optional download, by the core's id.
    case extra(String)

    public var tab: SettingsTab {
        switch self {
        case .importPage: .general
        case .accounts, .googlePhotos: .accounts
        case .extra: .extras
        }
    }
}
