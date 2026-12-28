import XCTest
@testable import Ravenglass

final class GitLabTests: XCTestCase {
    func testWhatIsTypedIsReadAsAnAddress() {
        for (typed, address) in [
            "gitlab.example.com": "https://gitlab.example.com",
            " https://GitLab.example.com/ \n": "https://gitlab.example.com",
            "gitlab.example.com:8443": "https://gitlab.example.com:8443",
            "https://example.com/gitlab/": "https://example.com/gitlab",
            "https://gitlab.example.com/shop/web/-/merge_requests/12?x=1": "https://gitlab.example.com/shop/web",
            "http://localhost:3000": "http://localhost:3000",
        ] { XCTAssertEqual(GitLab.read(typed), .address(address), typed) }
        // The token isn't sent where anyone could read it.
        XCTAssertEqual(GitLab.read("http://gitlab.example.com"), .open)
        XCTAssertEqual(GitLab.read("http://localhost.example.com"), .open)
        for typed in ["", "gitlab", "my server.com", "ftp://gitlab.example.com", "https://ann:secret@gitlab.example.com", "gitlab."] { XCTAssertEqual(GitLab.read(typed), .nothing, typed) }
    }

    func testAServerIsCalledByItsHost() {
        XCTAssertEqual(GitLab.host("https://gitlab.example.com"), "gitlab.example.com")
        XCTAssertEqual(GitLab.host("https://example.com:8443/gitlab"), "example.com:8443/gitlab")
        XCTAssertEqual(GitLab.tokenPage("https://gitlab.example.com")?.absoluteString, "https://gitlab.example.com/-/user_settings/personal_access_tokens?name=Ravenglass&scopes=read_api")
    }
}
