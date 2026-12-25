// SPDX-License-Identifier: GPL-3.0-or-later
// Cloud accounts (`cloud_places`), signing in to one, and the Google Photos album that exports are added to. The core does
// all of it through rclone; an upload to Google Photos is never a backup.
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class CloudModel {
    @ObservationIgnored unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    /// In the order they are offered.
    static let providers: [(id: CloudProvider, name: String)] = [
        (.googleDrive, "Google Drive"), (.onedrive, "OneDrive"), (.dropbox, "Dropbox"), (.box, "Box"),
        (.pcloud, "pCloud"), (.googlePhotos, "Google Photos"),
    ]
    static func name(_ p: CloudProvider) -> String { providers.first { $0.id == p }?.name ?? p.rawValue }

    // MARK: Accounts

    private(set) var places: CloudPlaces?
    /// The accounts could not be read: why.
    private(set) var failed: String?

    /// The album choice and the accounts are read apart: without rclone the choice is still known.
    func load() async {
        guard let client = app.client else { return }
        if !accountRead, let kept = try? await client.localGet(LocalGetReq(key: "google_photos")), !accountRead {
            if case .string(let name) = kept { account = name }
            accountRead = true
        }
        do {
            let read = try await client.cloudPlaces()
            places = read
            failed = read.error
        } catch {
            guard !Task.isCancelled else { return }
            failed = CardModel.message(error)
        }
    }

    /// Where a backup can go, with the words for it.
    var backups: [(dest: CardDest, words: String)] {
        (places?.icloud.map { [($0, "iCloud Drive")] } ?? [])
            + (places?.accounts ?? []).compactMap { a in a.backup.map { ($0, "\(a.label) (\(a.name))") } }
    }

    func words(_ dest: CardDest) -> String? { backups.first { $0.dest == dest }?.words }

    // MARK: Signing in

    private(set) var signIn = CardRun<CloudAccount>.idle
    private(set) var provider = CloudProvider.googleDrive
    /// The person's own Google client, for this run of the app only; rclone keeps it with the account.
    var clientId = ""
    var clientSecret = ""

    func connect(_ next: CloudProvider) async {
        guard !signIn.running else { return }
        provider = next
        stopping = false
        let google = next == .googleDrive || next == .googlePhotos
        let id = clientId.trimmingCharacters(in: .whitespaces)
        let secret = clientSecret.trimmingCharacters(in: .whitespaces)
        let own = google && !id.isEmpty && !secret.isEmpty
        let req = CloudConnectReq(clientId: own ? id : nil, clientSecret: own ? secret : nil, provider: next)
        let made = await app.runJob(self, \.signIn) {
            let job = try await $0.cloudConnect(req)
            if stopping { app.cancel(job) }  // Cancel came before the job had its id
            return job
        } pick: {
            if case .cloudConnect(let v)? = $0 { v } else { nil }
        }
        await load()
        if let made { app.say(.success, "\(made.label) is connected.") }
    }

    /// Cancel was asked and the sign-in is stopping.
    private(set) var stopping = false

    func stopSignIn() {
        stopping = true
        if let job = signIn.job { app.cancel(job) }
    }

    // MARK: Google Photos

    /// The account exports are added to; nil: off.
    private(set) var account: String?
    private var accountRead = false

    var photos: [CloudAccount] { (places?.accounts ?? []).filter { $0.provider == .googlePhotos } }
    /// `account` while rclone still has it.
    var album: String? { photos.contains { $0.name == account } ? account : nil }

    func use(_ name: String?) {
        let old = account
        account = name
        accountRead = true
        guard let client = app.client else { return }
        Task {
            do {
                try await client.localSet(LocalSetReq(key: "google_photos", value: name.map(JSON.string) ?? .null))
            } catch {
                account = old
                app.say(.error, "The Google Photos choice could not be saved. Try again.")
            }
        }
    }

    /// The uploads of this run of the app that are not done with: each keeps its own result and "Try again".
    private(set) var uploads: [AlbumUpload] = []
    /// They wait for each other: the core runs one at a time.
    @ObservationIgnored private var last: Task<Void, Never>?

    /// After an export: its JPEGs go to the album, or are offered when it was cancelled.
    func follow(album: String, photos: [String], folder: String, cancelled: Bool) async {
        if places == nil || !accountRead { await load() }
        guard let account else { return }
        guard self.album != nil else {
            return app.say(
                .error, "The Google Photos account \(account) is not there, so the export was not added to an album.",
                action: KitAction("Stop adding") { self.use(nil) })
        }
        // Good results have been read, and an offer for the same album is in this one.
        uploads.removeAll { $0.run.value.map { $0.failed.isEmpty && !$0.cancelled } ?? ($0.run.idle && $0.album == album) }
        let next = AlbumUpload(account: account, album: album, photos: photos, folder: folder)
        uploads.append(next)
        if !cancelled { send(next) }
    }

    func send(_ up: AlbumUpload) {
        guard !up.run.running else { return }
        up.stopping = false
        up.run = .running(nil)
        let before = last
        last = Task {
            await before?.value
            guard !up.stopping else { return up.run = .idle }
            _ = await app.runJob(up, \.run) {
                let job = try await $0.cloudAlbum(
                    CloudAlbumReq(account: up.account, album: up.album, folder: up.folder, photos: up.photos))
                if up.stopping { app.cancel(job) }
                return job
            } pick: {
                if case .cloudAlbum(let v)? = $0 { v } else { nil }
            }
            // In Export the result shows in its place.
            guard app.view != .export else { return }
            if up.run.error != nil || up.run.value?.failed.isEmpty == false {
                app.say(
                    .error, "Not every photo was added to \"\(up.album)\" in Google Photos.",
                    action: KitAction("Show") { self.app.go(.export) })
            } else if let done = up.run.value, !done.cancelled {
                app.say(.success, "The export is in \"\(done.album)\" in Google Photos.")
            }
        }
    }

    func stop(_ up: AlbumUpload) {
        up.stopping = true
        if let job = up.run.job { app.cancel(job) }
    }
}

/// One export on its way to an album.
@MainActor
@Observable
final class AlbumUpload: Identifiable {
    let account: String
    let album: String
    /// The photos whose exports in `folder` go up; the core finds the files, also those an earlier upload missed.
    let photos: [String]
    let folder: String
    fileprivate(set) var run = CardRun<AlbumReport>.idle
    /// Cancel was asked: the files being sent finish first.
    fileprivate(set) var stopping = false

    init(account: String, album: String, photos: [String], folder: String) {
        (self.account, self.album, self.photos, self.folder) = (account, album, photos, folder)
    }
}
