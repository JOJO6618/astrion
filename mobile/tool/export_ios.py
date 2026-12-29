"""Export signed universal and device-specific development IPAs from one archive."""
import argparse
import hashlib
import json
import plistlib
import re
import subprocess
import tempfile
from pathlib import Path
from typing import Optional

BUNDLE = 'com.cyjai.astrion.astrionMobile'
PRIMARY = 'asta_close_apricot'
CLASSIC = 'asta_original'
PREVIEWS = Path('Frameworks/App.framework/flutter_assets/assets/launcher')
ALL_SIZES = {20, 29, 40, 58, 60, 80, 87, 120, 152, 167, 180}


def read_plist(path: Path) -> dict:
    return plistlib.loads(path.read_bytes())


def export(archive: Path, folder: Path, model: Optional[str]) -> Path:
    options = folder.with_suffix('.plist')
    options.write_bytes(plistlib.dumps({
        'method': 'debugging',
        'destination': 'export',
        'signingStyle': 'automatic',
        'manageAppVersionAndBuildNumber': False,
        'thinning': model or '<none>',
    }))
    subprocess.run([
        'xcodebuild', '-exportArchive', '-archivePath', str(archive),
        '-exportPath', str(folder), '-exportOptionsPlist', str(options),
    ], check=True)
    packages = list(folder.glob('*.ipa'))
    if len(packages) != 1:
        raise ValueError(f'Expected one IPA in {folder}, found {len(packages)}')
    ipa = packages[0]
    if model:
        variants = read_plist(folder / 'app-thinning.plist')['variants']
        devices = {row['device'] for row in variants[ipa.name]['variantDescriptors']}
        if model not in devices:
            raise ValueError(f'Exported variant does not support {model}')
    return ipa


def originals(app: Path) -> dict[Path, bytes]:
    files = [p for p in app.glob('*.png') if p.name.startswith(('AppIcon', CLASSIC))]
    return {p.relative_to(app): p.read_bytes() for p in files}


def verify_icons(app: Path, source: Path, model: Optional[str]) -> list[int]:
    previews = {p.name: p.read_bytes() for p in (source / PREVIEWS).glob('asta_*.*')}
    actual = {p.name: p.read_bytes() for p in (app / PREVIEWS).glob('asta_*.*')}
    if len(previews) != 241 or actual != previews:
        raise ValueError('Launcher previews missing or changed during export')
    expected = {Path(name).stem for name in previews} - {PRIMARY}
    if len(expected) != 240 or CLASSIC not in expected or 'asta_original.png' not in previews:
        raise ValueError('Invalid launcher identities')
    protected = originals(source)
    if len(protected) != 4 or originals(app) != protected:
        raise ValueError('Primary or classic artwork changed during export')
    info = read_plist(app / 'Info.plist')
    platforms = ('CFBundleIcons', 'CFBundleIcons~ipad')
    required = platforms if not model else (platforms[1 if model.startswith('iPad') else 0],)
    for platform in platforms:
        if platform not in required and platform not in info:
            continue
        icons = info[platform]
        if (icons['CFBundlePrimaryIcon']['CFBundleIconName'] != 'AppIcon'
                or set(icons['CFBundleAlternateIcons']) != expected):
            raise ValueError(f'Unexpected launcher entries for {platform}')
    catalog = json.loads(subprocess.check_output([
        'xcrun', 'assetutil', '--info', str(app / 'Assets.car'),
    ]))
    sizes = {key: set() for key in expected}
    for item in catalog:
        name = item.get('Name')
        if name in sizes and item.get('PixelWidth'):
            sizes[name].add(item['PixelWidth'])
    if not sizes.pop(CLASSIC):
        raise ValueError('Classic icon missing from Assets.car')
    pixels = next(iter(sizes.values()))
    if not pixels or any(values != pixels for values in sizes.values()):
        raise ValueError('Incomplete or inconsistent alternate icon sizes')
    if model:
        if not pixels < ALL_SIZES or not pixels.intersection({120, 152, 167, 180}):
            raise ValueError(f'Unexpected thinned sizes: {sorted(pixels)}')
    elif pixels != ALL_SIZES:
        raise ValueError(f'Unexpected universal sizes: {sorted(pixels)}')
    return sorted(pixels)


def package_pair(archive: Path, output: Path, model: str) -> None:
    if output.exists():
        raise FileExistsError(f'Choose a new output directory: {output}')
    if not re.fullmatch(r'(?:iPhone|iPad)\d+,\d+', model):
        raise ValueError('Supply an Apple hardware model such as iPhone16,2')
    source = archive / 'Products/Applications/Runner.app'
    info = read_plist(source / 'Info.plist')
    version, build = info['CFBundleShortVersionString'], info['CFBundleVersion']
    if info['CFBundleIdentifier'] != BUNDLE or info['DTPlatformName'] != 'iphoneos':
        raise ValueError('Expected an Astrion Remote iPhoneOS archive')
    if not re.fullmatch(r'\d+(?:\.\d+)*', version) or not build.isdecimal():
        raise ValueError('Expected a numeric release version and build number')
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix='.ios-export-') as tmp:
        staging = Path(tmp) / 'verified'
        for variant in (None, model):
            label = variant.replace(',', '-') if variant else 'universal'
            ipa = export(archive, Path(tmp) / label, variant)
            unpack = Path(tmp) / f'unpacked-{label}'
            subprocess.run(['ditto', '-x', '-k', str(ipa), str(unpack)], check=True)
            app = unpack / 'Payload/Runner.app'
            subprocess.run(['codesign', '--verify', '--strict', '--deep', str(app)], check=True)
            actual = read_plist(app / 'Info.plist')
            for key in ('CFBundleIdentifier', 'CFBundleShortVersionString', 'CFBundleVersion'):
                if actual[key] != info[key]:
                    raise ValueError(f'Exported {key} differs from archive')
            pixels = verify_icons(app, source, variant)
            dest = staging / label / f'Astrion-Remote-{version}-b{build}-{label}.ipa'
            dest.parent.mkdir(parents=True)
            ipa.rename(dest)
            digest = hashlib.sha256(dest.read_bytes()).hexdigest()
            (dest.parent / 'SHA256SUMS').write_text(f'{digest}  {dest.name}\n')
            print(f'{dest.name} verified, {dest.stat().st_size} bytes, sizes {pixels}', flush=True)
        if output.exists():
            raise FileExistsError(output)
        staging.rename(output)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--model', required=True, help='Apple hardware model, e.g. iPhone16,2')
    args = parser.parse_args()
    package_pair(args.archive.resolve(), args.output.resolve(), args.model)
