import Foundation
import WebKit

@MainActor
final class YouTubeMusicService {
    static let shared = YouTubeMusicService()

    private let playerScript = Bundle.main.url(forResource: "playerAction", withExtension: "js")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) }

    func perform(_ action: [String: Any], in webView: WKWebView) async -> Any? {
        guard let playerScript, let kind = action["kind"] as? String,
              ["equalizer", "like", "create", "append"].contains(kind),
              webView.url?.host == "music.youtube.com" else { return nil }
        let header = kind == "equalizer" ? nil : await GoogleAuthService.shared.buildSapisidHashHeader()
        let arguments: [String: Any] = ["action": action, "authorization": header as Any? ?? NSNull()]
        return await run(webView, body: "return await (\(playerScript))(action, authorization);",
            arguments: arguments
        )
    }

    func evaluateInWebView(_ webView: WKWebView, js: String) async -> Any? {
        guard webView.url?.host == "music.youtube.com" else { return nil }
        let body = "if (location.origin !== 'https://music.youtube.com') return null; return await (\(js));"
        return await run(webView, body: body, arguments: [:])
    }

    private func run(_ webView: WKWebView, body: String, arguments: [String: Any]) async -> Any? {
        await withCheckedContinuation { continuation in
            webView.callAsyncJavaScript(body, arguments: arguments, in: nil, in: .page) { result in
                continuation.resume(returning: try? result.get())
            }
        }
    }

    /// Searches YouTube Music's InnerTube API inside the live `WKWebView` to find the matching `videoId`
    func searchTrack(in webView: WKWebView, title: String, artist: String) async -> [String: Any]? {
        let query = "\(artist) \(title)".trimmingCharacters(in: .whitespacesAndNewlines)
        guard let paramsData = try? JSONSerialization.data(withJSONObject: [query, title, artist]),
              let paramsJSON = String(data: paramsData, encoding: .utf8) else {
            return nil
        }

        let searchJS = """
        (async function() {
          try {
            const [q, reqTitle, reqArtist] = (\(paramsJSON));
            const ytcfg = window.ytcfg;
            const context = ytcfg ? ytcfg.get('INNERTUBE_CONTEXT') : {
              client: { clientName: 'WEB_REMIX', clientVersion: '1.20241020.01.00', hl: (navigator.language || 'en').toLowerCase().startsWith('es') ? 'es-419' : 'en', gl: 'US' }
            };
            const apiKey = ytcfg ? ytcfg.get('INNERTUBE_API_KEY') : '';
            const url = 'https://music.youtube.com/youtubei/v1/search?alt=json' + (apiKey ? '&key=' + apiKey : '');
            const res = await fetch(url, {
              method: 'POST',
              credentials: 'include',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({
                context,
                query: q,
                params: 'EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D'
              })
            });
            const data = await res.json();
            const sections = data?.contents?.tabbedSearchResultsRenderer?.tabs?.[0]?.tabRenderer?.content?.sectionListRenderer?.contents || [];
            for (const sec of sections) {
              const items = sec.musicShelfRenderer?.contents || [];
              for (const it of items) {
                const item = it.musicResponsiveListItemRenderer;
                if (!item) continue;
                const videoId =
                  item.overlay?.musicItemThumbnailOverlayRenderer?.content?.musicPlayButtonRenderer?.playNavigationEndpoint?.watchEndpoint?.videoId ||
                  item.playlistItemData?.videoId ||
                  item.navigationEndpoint?.watchEndpoint?.videoId;
                if (videoId) {
                  const matchedTitle = item.flexColumns?.[0]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs?.[0]?.text || reqTitle;
                  const matchedArtist = item.flexColumns?.[1]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs?.map(r => r.text).join('') || reqArtist;
                  const thumb = item.thumbnail?.musicThumbnailRenderer?.thumbnail?.thumbnails?.slice(-1)?.[0]?.url;
                  return JSON.stringify({
                    videoId,
                    title: matchedTitle,
                    artist: matchedArtist,
                    thumbnail: thumb || ('https://i.ytimg.com/vi/' + videoId + '/hqdefault.jpg')
                  });
                }
              }
            }
            const raw = JSON.stringify(data);
            const match = raw.match(/"videoId"\\s*:\\s*"([a-zA-Z0-9_-]{11})"/);
            if (match && match[1]) {
              return JSON.stringify({
                videoId: match[1],
                title: reqTitle,
                artist: reqArtist,
                thumbnail: 'https://i.ytimg.com/vi/' + match[1] + '/hqdefault.jpg'
              });
            }
            return null;
          } catch (e) {
            return null;
          }
        })()
        """

        if let jsonStr = await evaluateInWebView(webView, js: searchJS) as? String,
           let data = jsonStr.data(using: .utf8),
           let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            return parsed
        }
        return nil
    }

    /// Opens the selected track in the existing YouTube Music view.
    func playVideo(in webView: WKWebView, videoId: String) -> Bool {
        let trimmed = videoId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.range(of: "^[a-zA-Z0-9_-]{11}$", options: .regularExpression) != nil,
              var watchURL = URLComponents(
                  url: AppConfig.youtubeMusicHomeURL.appendingPathComponent("watch"),
                  resolvingAgainstBaseURL: false
              ) else {
            return false
        }

        watchURL.queryItems = [URLQueryItem(name: "v", value: trimmed)]
        guard let url = watchURL.url else { return false }
        return webView.load(URLRequest(url: url)) != nil
    }

    /// Fetches the signed-in YouTube Music account profile from `account_menu` inside the `WKWebView`
    @MainActor
    func fetchAccountProfile(in webView: WKWebView) async -> [String: Any] {
        let profileJS = """
        (async function() {
          try {
            const ytcfg = window.ytcfg;
            const context = ytcfg ? ytcfg.get('INNERTUBE_CONTEXT') : null;
            const apiKey = ytcfg ? ytcfg.get('INNERTUBE_API_KEY') : '';
            if (!context) {
              const imgAvatar = document.querySelector('ytmusic-settings-button img')?.src || '';
              return JSON.stringify({ name: '', email: '', avatar: imgAvatar });
            }
            const url = 'https://music.youtube.com/youtubei/v1/account/account_menu?alt=json' + (apiKey ? '&key=' + apiKey : '');
            const res = await fetch(url, {
              method: 'POST',
              credentials: 'include',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ context })
            });
            const data = await res.json();
            const header = data?.actions?.[0]?.openPopupAction?.popup?.multiPageMenuRenderer?.header?.activeAccountHeaderRenderer;
            const name = header?.accountName?.runs?.[0]?.text || '';
            const email = header?.email?.runs?.[0]?.text || header?.channelHandle?.runs?.[0]?.text || '';
            const avatar = header?.accountPhoto?.thumbnails?.slice(-1)?.[0]?.url || document.querySelector('ytmusic-settings-button img')?.src || '';
            return JSON.stringify({ name, email, avatar });
          } catch (e) {
            const fallbackAvatar = document.querySelector('ytmusic-settings-button img')?.src || '';
            return JSON.stringify({ name: '', email: '', avatar: fallbackAvatar });
          }
        })()
        """

        if let jsonStr = await evaluateInWebView(webView, js: profileJS) as? String,
           let data = jsonStr.data(using: .utf8),
           let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            return [
                "name": parsed["name"] as? String ?? "",
                "email": parsed["email"] as? String ?? "",
                "avatar": parsed["avatar"] as? String ?? "",
            ]
        }
        return ["name": "", "email": "", "avatar": ""]
    }
}
