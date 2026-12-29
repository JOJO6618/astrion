"""Assemble a separate simulator-only app from the actual attachment button."""
from pathlib import Path
import plistlib
import shutil
import subprocess

HERE = Path(__file__).resolve().parent
MOBILE = HERE.parents[1] / 'mobile'
SOURCE = MOBILE / 'ios/Runner'
BUILD = MOBILE / 'build/plus-ring-lab'
BUNDLE = 'org.example.AstrionPlusLab1228'


def extract() -> str:
    menu = (SOURCE / 'NativeMenus.swift').read_text()
    menu = menu[menu.index('enum NativeGlyph'):menu.index('// Transient anchors')]
    # No Flutter engine or event channel in this independent fixture.
    menu = '\n'.join(line for line in menu.splitlines() if not any(marker in line for marker in (
        'FlutterMethodChannel', 'FlutterViewController', 'events?.invokeMethod')))
    surface = (SOURCE / 'NativeMaterials.swift').read_text()
    surface = surface[surface.index('class NativeSurface:'):surface.index('private final class MaterialPlatformView')]
    controls = (HERE / 'LegacyAttachment.swift').read_text()
    assert controls.count('ComposerMenuButton(type: .system)') == 1
    controls = controls.replace('private let source = ComposerMenuButton(type: .system)',
                                'private let source: ComposerMenuButton')
    controls = controls.replace('    super.init(frame: frame)',
                                '    source = ComposerMenuButton(type: frame.midY > 550 ? .custom : .system)\n    super.init(frame: frame)', 1)
    return 'import UIKit\n' + menu + '\n' + surface + controls


def build() -> None:
    app = BUILD / 'RingLab.app'
    app.mkdir(parents=True, exist_ok=True)
    native = BUILD / 'Native.swift'
    native.write_text(extract())
    sdk = subprocess.check_output(['xcrun', '--sdk', 'iphonesimulator', '--show-sdk-path'], text=True).strip()
    subprocess.run(['xcrun', 'swiftc', '-sdk', sdk, '-target', 'arm64-apple-ios26.0-simulator',
                    '-swift-version', '5', '-module-cache-path', BUILD / 'modules',
                    '-parse-as-library', '-module-name', 'PlusProbe', native, HERE / 'Scene.swift',
                    '-o', app / 'RingLab'], check=True)
    shutil.copyfile(MOBILE / 'build/ios-sim/Build/Products/Debug-iphonesimulator/Runner.app/Assets.car', app / 'Assets.car')
    (app / 'Info.plist').write_bytes(plistlib.dumps({
        'CFBundleName': 'RingLab', 'CFBundleExecutable': 'RingLab',
        'CFBundleIdentifier': BUNDLE, 'CFBundlePackageType': 'APPL', 'CFBundleVersion': '1',
        'CFBundleShortVersionString': '1.0', 'CFBundleInfoDictionaryVersion': '6.0',
        'UILaunchScreen': {}, 'CFBundleSupportedPlatforms': ['iPhoneSimulator'],
        'UIDeviceFamily': [1], 'MinimumOSVersion': '26.0', 'LSRequiresIPhoneOS': True,
        'UIUserInterfaceStyle': 'Light',
    }))


if __name__ == '__main__':
    build()
