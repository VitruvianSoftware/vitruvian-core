// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import MacPermissions
import XCTest

/// The helper's JSON report and the source that reads it.
final class HelperReportTests: XCTestCase {
    private func decode(_ json: String) throws -> HelperPermissionReport {
        try JSONDecoder().decode(HelperPermissionReport.self, from: Data(json.utf8))
    }

    func testDecodesReport() throws {
        let report = try decode("""
        {"services":[{"service":"screen_recording","status":"granted"},\
        {"service":"accessibility","status":"denied"}],\
        "responsible_path":"/A.app/Contents/MacOS/a"}
        """)
        XCTAssertEqual(report.status(for: .screenRecording), .granted)
        XCTAssertEqual(report.status(for: .accessibility), .denied)
        XCTAssertEqual(report.status(for: .camera), .unknown)
        XCTAssertEqual(report.responsiblePath, "/A.app/Contents/MacOS/a")
    }

    func testUnknownServiceSkippedAndUnknownStatusIsUnknown() throws {
        let report = try decode("""
        {"services":[{"service":"teleport","status":"granted"},\
        {"service":"camera","status":"maybe"}]}
        """)
        XCTAssertEqual(report.status(for: .camera), .unknown)
        XCTAssertNil(report.responsiblePath)
    }

    func testEmptyObjectDecodesAsNoServices() throws {
        let report = try decode("{}")
        for permission in MacPermission.allCases {
            XCTAssertEqual(report.status(for: permission), .unknown)
        }
    }

    func testHelperDownReadsUnknownWithNote() async {
        let source = HelperStatusSource(fetch: { throw URLError(.cannotConnectToHost) })
        let requirement = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: nil))
        let status = await source.status(for: requirement)
        XCTAssertEqual(status, RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't running"))
        let path = await source.responsiblePath()
        XCTAssertNil(path)
    }

    func testReportReadsThroughTheSource() async {
        let report = HelperPermissionReport(
            services: [.init(service: "camera", status: "granted")],
            responsiblePath: "/B.app/Contents/MacOS/b")
        let source = HelperStatusSource(fetch: { report })
        let requirement = PermissionRequirement(.camera, reason: "r", origin: .helper(appURL: nil))
        let status = await source.status(for: requirement)
        XCTAssertEqual(status, RequirementStatus(overall: .granted))
        let path = await source.responsiblePath()
        XCTAssertEqual(path, "/B.app/Contents/MacOS/b")
    }

    func testPreflightOfBogusServiceIsNotGranted() {
        XCTAssertNotEqual(TCCPreflight.status(service: "kTCCServiceBogusForTest"), .granted)
    }
}
