import Cocoa
import WebKit

@main
struct MacSmoke {
    @MainActor
    static func main() async throws {
        let service = AppleMusicService.shared
        let data = await service.runJXA(script: "'x'.repeat(1048576)")
        precondition(data?.utf8.count == 1_048_576, "Large library output was truncated")
        precondition(GoogleAuthService.allowsPlayerURL(GoogleAuthService.loginURL))
        precondition(!GoogleAuthService.allowsPlayerURL(URL(string: "https://music.youtube.com.invalid")!))
        precondition(!GoogleAuthService.allowsPlayerURL(URL(string: "http://music.youtube.com")!))
        print("Swift navigation and 1 MiB pipe checks passed")
    }
}
