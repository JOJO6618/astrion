import Flutter
import UIKit
import XCTest
@testable import Runner

@MainActor
final class StatusMotionTests: XCTestCase {
  func testPresentationMovesWithoutDisplayLink() async throws {
    let host = try XCTUnwrap(UIApplication.shared.windows.first { $0.isKeyWindow })
    let dot = StatusPulse(frame: CGRect(x: 10, y: 100, width: 24, height: 24))
    let light = CaptionLight(frame: CGRect(x: 50, y: 100, width: 150, height: 24))
    dot.apply(["tint": 0xff00a5f6, "effect": ["card": true]])
    let bitmap = UIGraphicsImageRenderer(size: light.bounds.size).pngData { ctx in
      ctx.fill(CGRect(x: 0, y: 0, width: 140, height: 20))
    }
    let effect: [String: Any] = ["mask": FlutterStandardTypedData(bytes: bitmap), "durationMs": 1450]
    light.apply(["tint": 0xff222222, "effect": effect])
    host.addSubview(dot)
    host.addSubview(light)
    defer { dot.removeFromSuperview(); light.removeFromSuperview() }
    let ring = try XCTUnwrap(dot.layer.sublayers?.first)
    let strip = try XCTUnwrap(light.layer.sublayers?.first)
    var scales = [CGFloat]()
    var positions = [CGFloat]()
    for _ in 0..<7 {
      try await Task.sleep(nanoseconds: 120_000_000)
      scales.append(try XCTUnwrap(ring.presentation()).transform.m11)
      positions.append(try XCTUnwrap(strip.presentation()).position.x)
    }
    XCTAssertGreaterThan(scales.max()! - scales.min()!, 0.08)
    XCTAssertGreaterThan(positions.max()! - positions.min()!, 40)
  }

  func testPulseHasNoMaterialAndStopsOnDetach() throws {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let dot = StatusPulse(frame: CGRect(x: 0, y: 0, width: 24, height: 24))
    dot.apply(["tint": 0xff00a5f6, "effect": ["card": true]])
    let layers = try XCTUnwrap(dot.layer.sublayers)
    XCTAssertTrue(dot.subviews.isEmpty)
    XCTAssertFalse(dot.isUserInteractionEnabled)
    XCTAssertTrue(dot.accessibilityElementsHidden)
    XCTAssertEqual(layers.map { $0.bounds.width }, [24, 10])
    XCTAssertTrue(layers.allSatisfy { $0.animationKeys() == nil })
    window.addSubview(dot)
    XCTAssertTrue(dot.canAnimate)
    for layer in layers {
      let group = try XCTUnwrap(layer.animation(forKey: "pulse") as? CAAnimationGroup)
      XCTAssertEqual(group.duration, 0.9, accuracy: 0.001)
      XCTAssertTrue(group.autoreverses)
      XCTAssertTrue(group.repeatCount.isInfinite)
      let animations = try XCTUnwrap(group.animations as? [CABasicAnimation])
      XCTAssertEqual(animations.map(\.keyPath), ["transform.scale", "opacity"])
      let scale = try XCTUnwrap(animations.first?.fromValue as? NSNumber)
      let small = layer.bounds.width == 24 ? 17.0 : 8.0
      XCTAssertEqual(scale.doubleValue * layer.bounds.width, small, accuracy: 0.001)
    }
    dot.apply(["tint": 0xff2db4ff, "effect": ["card": false]])
    XCTAssertTrue(layers[0].isHidden)
    XCTAssertNil(layers[0].animationKeys())
    XCTAssertEqual(layers[1].bounds.width, 8)
    XCTAssertEqual(layers[1].animationKeys(), ["pulse"])
    dot.removeFromSuperview()
    XCTAssertTrue(layers.allSatisfy { $0.animationKeys() == nil })
    window.addSubview(dot)
    XCTAssertEqual(layers[1].animationKeys(), ["pulse"])
  }

  func testCaptionMaskLifetimeAndTiming() throws {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let light = CaptionLight(frame: CGRect(x: 0, y: 0, width: 166, height: 24))
    window.addSubview(light)
    let strip = try XCTUnwrap(light.layer.sublayers?.first as? CAGradientLayer)
    XCTAssertTrue(strip.isHidden)
    let bitmap = UIGraphicsImageRenderer(size: light.bounds.size).pngData { ctx in
      ctx.fill(CGRect(x: 3, y: 0, width: 34, height: 20))
    }
    for duration in [1450, 2400] {
      let effect: [String: Any] = ["mask": FlutterStandardTypedData(bytes: bitmap),
                                   "durationMs": duration]
      light.apply(["tint": 0xff222222, "effect": effect])
      XCTAssertFalse(strip.isHidden)
      XCTAssertNotNil(light.layer.mask?.contents)
      XCTAssertEqual(light.layer.mask?.frame, light.bounds)
      let motion = try XCTUnwrap(strip.animation(forKey: "sweep") as? CABasicAnimation)
      XCTAssertEqual(motion.duration, Double(duration) / 1000, accuracy: 0.0001)
      XCTAssertEqual(motion.keyPath, "position.x")
      XCTAssertEqual((motion.toValue as? NSNumber)?.doubleValue, 225)
      XCTAssertTrue(motion.repeatCount.isInfinite)
    }
    light.bounds.size.width = 124
    light.setNeedsLayout()
    light.layoutIfNeeded()
    let changed = try XCTUnwrap(strip.animation(forKey: "sweep") as? CABasicAnimation)
    XCTAssertEqual((changed.toValue as? NSNumber)?.doubleValue, 183)
    light.removeFromSuperview()
    XCTAssertNil(strip.animationKeys())
    window.addSubview(light)
    XCTAssertNotNil(strip.animation(forKey: "sweep"))
    light.apply([:])
    XCTAssertTrue(strip.isHidden)
    XCTAssertNil(strip.animationKeys())
    XCTAssertNil(light.layer.mask?.contents)
  }
}
