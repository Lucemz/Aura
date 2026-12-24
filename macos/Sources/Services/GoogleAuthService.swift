import Foundation
import WebKit
import Cocoa

@MainActor
final class GoogleAuthService {
    static let shared = GoogleAuthService()
    static let loginURL = URL(string: "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Fnext%3Dhttps%253A%252F%252Fmusic.youtube.com%252F")!
    private let sessionScript = Bundle.main.url(forResource: "session", withExtension: "js")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) }

    static func allowsPlayerURL(_ url: URL) -> Bool {
        guard url.scheme == "https", url.port == nil || url.port == 443 else { return false }
        return ["music.youtube.com", "accounts.google.com", "accounts.youtube.com",
                "consent.google.com", "consent.youtube.com", "www.youtube.com", "youtube.com"].contains(url.host)
    }

    func session(in player: WKWebView) async -> String {
        guard let sessionScript else { return "checking" }
        return (try? await player.evaluateJavaScript(sessionScript)) as? String ?? "checking"
    }

    func getSapisidFromCookieStore() async -> String? {
        let cookies = await WKWebsiteDataStore.default().httpCookieStore.allCookies()
        for c in cookies where [".youtube.com", "youtube.com", "music.youtube.com"].contains(c.domain) {
            if c.name == "SAPISID" || c.name == "__Secure-3PAPISID" {
                return c.value
            }
        }
        return nil
    }

    func buildSapisidHashHeader() async -> String? {
        guard let sapisid = await getSapisidFromCookieStore() else { return nil }
        let ts = Int(Date().timeIntervalSince1970)
        let hash = CryptoUtils.sha1Hex("\(ts) \(sapisid) https://music.youtube.com")
        return "SAPISIDHASH \(ts)_\(hash) SAPISID1PHASH \(ts)_\(hash) SAPISID3PHASH \(ts)_\(hash)"
    }

    func clearYouTubeSession() async {
        try? FileManager.default.removeItem(at: AppConfig.googleCookiesCacheFileURL)
        try? FileManager.default.removeItem(at: AppConfig.chromeAuthProfileDirectory)
        let store = WKWebsiteDataStore.default()
        let records = await store.dataRecords(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes())
        for rec in records where ["youtube.com", "google.com"].contains(rec.displayName) {
            await store.removeData(ofTypes: rec.dataTypes, for: [rec])
        }
    }
}
