import Foundation
import Security
import XCTest
import UIKit
@testable import Runner

final class RunnerTests: XCTestCase {
    @MainActor
    func testNativeGlassAndCorners() throws {
        let material = MaterialSurface(frame: CGRect(x: 0, y: 0, width: 44, height: 44))
        material.apply(["kind": "glass", "dark": false, "radius": 22])
        material.layoutIfNeeded()
        let view = material.effectView
        XCTAssertFalse(material.isUserInteractionEnabled)
        XCTAssertTrue(material.accessibilityElementsHidden)
        XCTAssertEqual(view.frame, material.bounds)
        if UIAccessibility.isReduceTransparencyEnabled || UIAccessibility.isDarkerSystemColorsEnabled {
            XCTAssertNil(view.effect)
        } else if #available(iOS 26.0, *) {
            let glass = try XCTUnwrap(view.effect as? UIGlassEffect)
            XCTAssertTrue(glass.isInteractive)
        } else {
            XCTAssertTrue(view.effect is UIBlurEffect)
        }
        material.apply(["kind": "glass", "dark": true, "radius": 20, "tint": 0xff00a5f6])
        material.frame.size = CGSize(width: 358, height: 87)
        material.layoutIfNeeded()
        XCTAssertEqual(material.overrideUserInterfaceStyle, .dark)
        XCTAssertEqual(view.bounds.size, material.bounds.size)
    }

    @MainActor
    func testProgressiveMasksTrackBoundsAndFaceOppositeDirections() throws {
        for top in [true, false] {
            let surface = MaterialSurface(frame: CGRect(x: 0, y: 0, width: 402, height: 118))
            surface.apply(["kind": top ? "top" : "bottom", "dark": false])
            surface.layoutIfNeeded()
            let mask = try XCTUnwrap(surface.effectView.mask?.layer as? CAGradientLayer)
            XCTAssertEqual(mask.startPoint.y, top ? 0 : 1)
            XCTAssertEqual(mask.endPoint.y, top ? 1 : 0)
            XCTAssertNil(surface.mask)
            let alpha = try XCTUnwrap(mask.colors as? [CGColor]).map { $0.alpha }
            XCTAssertEqual(alpha.first, 1)
            XCTAssertEqual(alpha.last, 0)
            XCTAssertEqual(alpha.sorted(by: >), alpha)
            XCTAssertGreaterThan(Set(alpha).count, 4)
            surface.frame.size = CGSize(width: 812, height: 86)
            surface.layoutIfNeeded()
            XCTAssertEqual(surface.effectView.mask?.frame, surface.bounds)
        }
    }

    // A mis-signed simulator build can open the address page but fail to read
    // credentials on every launch. Test only a unique, short-lived sample.
    func testAppKeychain() throws {
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "AstrionRemote.StorageSmoke",
            kSecAttrAccount as String: UUID().uuidString
        ]
        let data = Data("local-only".utf8)
        var write = item
        write[kSecValueData as String] = data
        write[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(write as CFDictionary, nil)
        XCTAssertEqual(status, errSecSuccess)
        guard status == errSecSuccess else { return }
        defer { XCTAssertEqual(SecItemDelete(item as CFDictionary), errSecSuccess) }
        var query = item
        query[kSecReturnData as String] = true
        var read: CFTypeRef?
        XCTAssertEqual(SecItemCopyMatching(query as CFDictionary, &read), errSecSuccess)
        XCTAssertEqual(read as? Data, data)
    }

    func testLocalFlutterResourcesAndRefreshConfiguration() throws {
        let app = Bundle.main
        let bundleID = try XCTUnwrap(app.bundleIdentifier)
        let assets = app.bundleURL.appendingPathComponent("Frameworks/App.framework/flutter_assets")
        for resource in ["AssetManifest.bin", "assets/icon.png", "assets/lilac.png", "fonts/MaterialIcons-Regular.otf"] {
            let file = assets.appendingPathComponent(resource)
            XCTAssertTrue(FileManager.default.fileExists(atPath: file.path), resource)
        }
        let jobs = app.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String]
        XCTAssertEqual(jobs, [bundleID + ".activity"])
        let modes = app.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String]
        XCTAssertTrue(modes?.contains("fetch") == true)
        for name in ["NSCameraUsageDescription", "NSPhotoLibraryUsageDescription",
                     "NSMicrophoneUsageDescription", "NSSpeechRecognitionUsageDescription"] {
            XCTAssertFalse(try XCTUnwrap(app.object(forInfoDictionaryKey: name) as? String).isEmpty)
        }
    }
}
