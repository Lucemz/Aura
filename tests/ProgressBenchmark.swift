import Cocoa
import WebKit

final class Receiver: NSObject, WKScriptMessageHandler {
    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let output = message.body as? String else { exit(1) }
        print(output)
        guard let rows = try? JSONSerialization.jsonObject(with: Data(output.utf8)) as? [[String: Any]],
              rows.count == 3 else { exit(1) }
        for row in rows {
            guard let visible = row["visible"] as? Int, (1..<80).contains(visible),
                  row["last"] as? Bool == true else { exit(1) }
        }
        exit(0)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
// An offscreen WKWebView normally suspends the JavaScript timers used by the session test.
if #available(macOS 14, *) { config.preferences.inactiveSchedulingPolicy = .none }
config.userContentController.add(Receiver(), name: "test")
let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 1240, height: 820), configuration: config)
let html = try String(contentsOfFile: CommandLine.arguments[1], encoding: .utf8)
view.loadHTMLString(html, baseURL: nil)
DispatchQueue.main.asyncAfter(deadline: .now() + 45) { print("WebKit checks timed out"); exit(1) }
app.run()
