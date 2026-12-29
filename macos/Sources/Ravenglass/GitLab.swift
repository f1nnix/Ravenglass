// GitLab: the tokens, and carrying the core's questions there. The core
// says what to ask and reads the answers; a token is added here, on the way
// out, and goes nowhere but to the address it was given for.

import Foundation
import RavenglassRust
import Security

extension AccountItem {
    /// `gitlab.example.com`: what the user calls it.
    var host: String { GitLab.host(address) }
}

/// One for each address, in the user's Keychain. A scripted run keeps its
/// own in memory.
enum Tokens {
    private static let lock = NSLock()
    /// Asked of the Keychain once: it may ask the user each time.
    nonisolated(unsafe) private static var known: [String: String] = [:]

    private static func query(_ address: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: "Ravenglass GitLab", kSecAttrAccount: address]
    }

    static func token(_ address: String) -> String? {
        lock.lock()
        defer { lock.unlock() }
        if let t = known[address] { return t }
        if Script.isOn { return nil }
        var q = query(address), found: CFTypeRef?
        (q[kSecReturnData], q[kSecMatchLimit]) = (true, kSecMatchLimitOne)
        guard SecItemCopyMatching(q as CFDictionary, &found) == errSecSuccess, let data = found as? Data, let t = String(data: data, encoding: .utf8) else { return nil }
        known[address] = t
        return t
    }

    /// `false`: the Keychain didn't take it; it is good till the program ends.
    @discardableResult
    static func set(_ token: String?, for address: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        known[address] = token
        if Script.isOn { return true }
        guard let token else { return SecItemDelete(query(address) as CFDictionary) == errSecSuccess }
        let data = [kSecValueData: Data(token.utf8)] as CFDictionary
        let status = SecItemUpdate(query(address) as CFDictionary, data)
        guard status == errSecItemNotFound else { return status == errSecSuccess }
        var new = query(address)
        (new[kSecValueData], new[kSecAttrAccessible], new[kSecAttrLabel]) = (Data(token.utf8), kSecAttrAccessibleAfterFirstUnlock, "Ravenglass: \(GitLab.host(address))")
        return SecItemAdd(new as CFDictionary, nil) == errSecSuccess
    }
}

final class GitLab: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    static let shared = GitLab()

    private lazy var session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        (c.timeoutIntervalForRequest, c.timeoutIntervalForResource, c.httpShouldSetCookies) = (20, 60, false)
        return URLSession(configuration: c, delegate: self, delegateQueue: nil)
    }()

    static func host(_ address: String) -> String {
        guard let u = URLComponents(string: address), let host = u.host else { return address }
        return host + (u.port.map { ":\($0)" } ?? "") + u.path
    }

    // ----- asking -------------------------------------------------------------------

    /// What the core asks, in the name of the account there.
    func ask(_ address: String, _ method: String, _ path: String, body: String?) -> WebReply {
        guard let token = Tokens.token(address) else { return WebReply(status: 401, body: Data(), trouble: nil, neverLeft: true) }
        return ask(address, path, token: token, method, body: body)
    }

    /// Waits for the answer: never on the main thread. What changes something
    /// there is sent only once: without an answer nobody knows whether it has
    /// arrived.
    func ask(_ address: String, _ path: String, token: String?, _ method: String = "GET", body: String? = nil) -> WebReply {
        guard let url = URL(string: "\(address)/api/v4/\(path)") else { return WebReply(status: 0, body: Data(), trouble: address, neverLeft: true) }
        var r = URLRequest(url: url)
        if let token { r.setValue(token, forHTTPHeaderField: "PRIVATE-TOKEN") }
        r.setValue("application/json", forHTTPHeaderField: "Accept")
        r.httpMethod = method
        if let body {
            r.httpBody = Data(body.utf8)
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var reply = WebReply(status: 0, body: Data(), trouble: nil, neverLeft: false)
        session.dataTask(with: r) { data, response, error in
            reply = WebReply(status: UInt16(clamping: (response as? HTTPURLResponse)?.statusCode ?? 0), body: data ?? Data(), trouble: error?.localizedDescription,
                             neverLeft: (error as? URLError).map { Self.noWay.contains($0.code) } ?? false)
            done.signal()
        }.resume()
        done.wait()
        return reply
    }

    /// The connection was never made. After any other error what was sent may
    /// have arrived.
    private static let noWay: Set<URLError.Code> = [
        .notConnectedToInternet, .dataNotAllowed, .internationalRoamingOff, .cannotFindHost, .dnsLookupFailed, .cannotConnectToHost, .appTransportSecurityRequiresSecureConnection,
        .secureConnectionFailed, .serverCertificateUntrusted, .serverCertificateHasBadDate, .serverCertificateHasUnknownRoot, .serverCertificateNotYetValid, .clientCertificateRejected, .clientCertificateRequired,
    ]

    /// The token would go along to where the answer points: only within the
    /// same server. What is sent goes nowhere else: on the way it would turn
    /// into a question, and the answer to that would be taken for a yes.
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        let (from, to) = (task.originalRequest?.url, request.url)
        completionHandler(task.originalRequest?.httpMethod == "GET" && from?.scheme == to?.scheme && from?.host() == to?.host() && from?.port == to?.port ? request : nil)
    }

    // ----- signing in ---------------------------------------------------------------

    enum Typed: Equatable {
        case address(String)
        /// Anyone on the way could read the token.
        case open
        case nothing
    }

    /// What the user typed or pasted, as the address of a server.
    static func read(_ typed: String) -> Typed {
        var s = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty, !s.contains(" ") else { return .nothing }
        if !s.contains("://") { s = "https://\(s)" }
        guard let u = URLComponents(string: s), let host = u.host?.lowercased(), u.user == nil, u.password == nil else { return .nothing }
        let isHere = ["localhost", "127.0.0.1"].contains(host)
        guard isHere || host.contains("."), !host.hasPrefix("."), !host.hasSuffix(".") else { return .nothing }
        guard u.scheme == "https" || (u.scheme == "http" && isHere) else { return u.scheme == "http" ? .open : .nothing }
        // A page of it will do too.
        var path = u.path.components(separatedBy: "/-/")[0]
        while path.hasSuffix("/") { path.removeLast() }
        return .address("\(u.scheme!)://\(host)\(u.port.map { ":\($0)" } ?? "")\(path)")
    }

    /// Where the user makes a token, filled in.
    static func tokenPage(_ address: String) -> URL? { URL(string: "\(address)/-/user_settings/personal_access_tokens?name=Ravenglass&scopes=api") }

    enum Refusal: Error, Equatable {
        case token, scope, notGitLab
        case unreachable(String)
    }

    /// Which address GitLab answers at: with a path it is under that path, or
    /// what was pasted is a page of it. Asked without a token, before the user
    /// gives one away. Waits for the answers: never on the main thread.
    func find(_ address: String) -> Result<String, Refusal> {
        var at = [address]
        if var u = URLComponents(string: address), !u.path.isEmpty {
            u.path = ""
            u.string.map { at.append($0) }
        }
        for a in at {
            let r = ask(a, "user", token: nil)
            if r.status == 0 { return .failure(.unreachable(r.trouble ?? "")) }
            if r.status >= 500 { return .failure(.unreachable("HTTP \(r.status)")) }
            // It says who it is by saying no in its own way.
            if r.status == 401, (try? JSONSerialization.jsonObject(with: r.body)) is [String: Any] { return .success(a) }
        }
        return .failure(.notGitLab)
    }

    /// Who the token is of. Waits for the answers: never on the main thread.
    func signIn(_ address: String, _ token: String) -> Result<AccountItem, Refusal> {
        struct User: Decodable { let username: String }
        let who = ask(address, "user", token: token)
        switch who.status {
        case 0: return .failure(.unreachable(who.trouble ?? ""))
        case 401: return .failure(.token)
        case 403: return .failure(.scope)
        case 200: break
        default: return .failure(.unreachable("HTTP \(who.status)"))
        }
        guard let user = try? JSONDecoder().decode(User.self, from: who.body) else { return .failure(.notGitLab) }
        // A token may be good for its user's name alone.
        let list = ask(address, "merge_requests?per_page=1", token: token)
        switch list.status {
        case 200: return .success(AccountItem(address: address, user: user.username))
        case 401, 403: return .failure(.scope)
        default: return .failure(.unreachable(list.trouble ?? "HTTP \(list.status)"))
        }
    }
}
