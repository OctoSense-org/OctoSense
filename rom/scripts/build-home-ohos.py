#!/usr/bin/env python3
"""Build a signed Home HAP using an existing DevEco SDK and signing profile."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
# The OctoSense repository: Home is phone/, the runtime locks and the
# framework checkouts (.sources/, tools/setup.py) are at its root.
REPO = ROOT.parent


def read_json5(path):
    # Preserve quoted strings while removing comments and trailing commas from
    # the generated DevEco templates. Signing input itself is ordinary JSON.
    token = re.compile(r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*[\s\S]*?\*/|,\s*(?=[}\]])')
    return json.loads(token.sub(lambda m: m.group() if m.group().startswith('"') else '', path.read_text()))


# The one line of phone/ohos/EntryAbility.ets that decides whether launch
# parameters reach Makepad's environment. Only --dev-mode turns it on.
FORWARD_LAUNCH_PARAMETERS = 'const FORWARD_LAUNCH_PARAMETERS: boolean = false;'


def stage_entry_ability(project, home, forward_launch_parameters):
    """Copy the product's EntryAbility over the template's. Any app can start
    the exported ability with parameters, and Makepad turns each `makepad.*`
    one into environment variables. Only --dev-mode forwards test hooks."""
    source = (home / 'ohos/EntryAbility.ets').read_text()
    if source.count(FORWARD_LAUNCH_PARAMETERS) != 1:
        raise RuntimeError('EntryAbility.ets must declare FORWARD_LAUNCH_PARAMETERS false exactly once')
    if forward_launch_parameters:
        source = source.replace(FORWARD_LAUNCH_PARAMETERS, FORWARD_LAUNCH_PARAMETERS.replace('false', 'true'))
    target = project / 'entry/src/main/ets/entryability/EntryAbility.ets'
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(source)


def stage_keyboard(project, home):
    # Never discard callback context when the pinned bridge changes.
    subprocess.run(['patch', '--batch', '--forward', '-F', '0', '-p1', '-i',
                    str(home / 'ohos/keyboard.patch')], cwd=project, check=True)


def stage_portable_module(project):
    """Use the gallery's system save dialog and compress native libraries."""
    path = project / 'entry/src/main/module.json5'
    manifest = read_json5(path)
    module = manifest['module']
    module['requestPermissions'] = [
        entry for entry in module['requestPermissions']
        if entry['name'] != 'ohos.permission.WRITE_IMAGEVIDEO'
    ]
    module['compressNativeLibs'] = True
    path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + '\n')


def stage_app_icons(project, home):
    """Replace the pinned template's application, ability and launch icons."""
    source = home / 'ohos/icons'
    app_media = project / 'AppScope/resources/base/media'
    entry_media = project / 'entry/src/main/resources/base/media'
    app_media.mkdir(parents=True, exist_ok=True)
    entry_media.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source / 'app_icon.png', app_media / 'app_icon.png')
    shutil.copy2(source / 'app_icon.png', entry_media / 'startIcon.png')
    for name in ('foreground.png', 'background.png'):
        shutil.copy2(source / name, entry_media / name)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--deveco-home', required=True, type=Path)
    p.add_argument('--signing-config', required=True, type=Path,
                   help='External JSON array of existing DevEco signingConfigs; never printed')
    p.add_argument('--bundle-id', default='dev.makepad.octosense')
    p.add_argument('--packager', required=True, type=Path)
    p.add_argument('--compatible-sdk', default='6.0.1(21)')
    p.add_argument('--remote-port', type=int, help='Validation only: app-owned loopback inspection')
    development = p.add_mutually_exclusive_group()
    development.add_argument('--dev-mode', action='store_true', dest='forward_launch_parameters',
                             help='Development build with launch-time test hooks. Needs a separate --bundle-id')
    development.add_argument('--studio-tools', action='store_true',
                             help='Compile developer options for Studio without launch-time test hooks. '
                                  'Needs a separate --bundle-id')
    p.add_argument('--portable-hap', action='store_true',
                   help='Compress native libraries and use the system gallery save dialog with a normal profile')
    p.add_argument('--offline', action='store_true')
    args = p.parse_args()
    for name in ('deveco_home', 'signing_config', 'packager'):
        setattr(args, name, getattr(args, name).expanduser().resolve())
    if args.remote_port is not None and not 1024 <= args.remote_port <= 65535:
        p.error('--remote-port must be between 1024 and 65535')
    if not re.fullmatch(r'[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)+', args.bundle_id):
        p.error('Invalid bundle ID')
    args.dev_mode = args.forward_launch_parameters or args.studio_tools
    if args.dev_mode and args.bundle_id == 'dev.makepad.octosense':
        if args.studio_tools:
            p.error('A --studio-tools build includes developer options and needs a separate --bundle-id')
        p.error('A --dev-mode build takes launch-time test hooks; give it a separate --bundle-id')
    if args.signing_config.is_relative_to(REPO):
        p.error('Keep signing configuration outside the checkout')
    configs = json.loads(args.signing_config.read_text())
    default = next((c for c in configs if c['name'] == 'default'), None)
    if default is None:
        p.error('Signing configuration must contain a "default" entry')
    material = default['material']
    for name in ('profile', 'certpath', 'storeFile'):
        path = Path(material[name]).expanduser().resolve()
        if not path.is_file() or path.is_relative_to(REPO):
            p.error('Signing material must exist outside the checkout')
        material[name] = str(path)
    # A profile authorizes one bundle ID. Do not silently substitute another
    # installed application's identity to make a signing failure disappear.
    profile = subprocess.run(['openssl', 'cms', '-verify', '-inform', 'DER', '-in', material['profile'],
                              '-noverify'], check=True, capture_output=True).stdout
    if json.loads(profile)['bundle-info']['bundle-name'] != args.bundle_id:
        p.error('Signing profile does not authorize --bundle-id')
    sdk = args.deveco_home / 'sdk/default/openharmony'
    cmake = sdk / 'native/build-tools/cmake/bin'
    if not (cmake / 'cmake').is_file() or not args.packager.is_file():
        p.error('Existing DevEco CMake and cargo-makepad are required')
    subprocess.run(['python3', str(REPO / 'tools/setup.py'), '--check'], cwd=REPO, check=True)
    env = dict(os.environ, OCTOSENSE_WORKSPACE=str(REPO / '.sources'))
    # OpenHarmony builds a self-contained cdylib (no `-C prefer-dynamic`), so
    # ThinLTO + low codegen-units + symbol stripping work cleanly and shrink
    # libmakepad.so while enabling cross-crate inlining across Makepad + shell.
    env.setdefault('CARGO_PROFILE_RELEASE_LTO', 'thin')
    env.setdefault('CARGO_PROFILE_RELEASE_CODEGEN_UNITS', '4')
    env.setdefault('CARGO_PROFILE_RELEASE_STRIP', 'symbols')
    java_home = args.deveco_home / 'jbr/Contents/Home'
    if not (java_home / 'bin/java').is_file():
        p.error('The existing DevEco Java runtime is required')
    env['JAVA_HOME'] = str(java_home)
    env['PATH'] = os.pathsep.join([str(java_home / 'bin'), str(cmake), env.get('PATH', '')])
    env.pop('CARGO_TARGET_DIR', None)
    env.pop('MAKEPAD_REMOTE', None)
    if args.remote_port:
        env['MAKEPAD_REMOTE'] = str(args.remote_port)
    cargo_args = ['-p', 'octosense-home', '--release', '--locked']
    if args.dev_mode:
        cargo_args += ['--features', 'dev-mode']
    if args.offline:
        cargo_args.append('--offline')
    command = [str(args.packager), 'makepad', 'ohos', '--deveco-home=' + str(args.deveco_home), '--arch=aarch64']
    home = REPO / 'phone'
    subprocess.run(command + ['deveco'] + cargo_args, cwd=home, env=env, check=True)
    project = home / 'target/makepad-open-harmony/octosense_home'
    # The packager override can come from another checkout. Always take the
    # ArkTS shell and metadata from this product's pinned framework source.
    shutil.copytree(REPO / '.sources/makepad/tools/open_harmony/deveco', project, dirs_exist_ok=True)
    stage_app_icons(project, home)
    # Product-owned window policy: keep native system navigation visible and
    # keep the floating controls inside its safe area.
    stage_entry_ability(project, home, args.forward_launch_parameters)
    if args.portable_hap:
        stage_portable_module(project)
    stage_keyboard(project, home)
    app_path = project / 'AppScope/app.json5'
    app = read_json5(app_path)
    app['app']['bundleName'] = args.bundle_id
    app_path.write_text(json.dumps(app, indent=2) + '\n')
    for path in [project / 'AppScope/resources/base/element/string.json',
                 *project.glob('entry/src/main/resources/*/element/string.json')]:
        value = read_json5(path)
        for item in value['string']:
            if item['name'] in ('app_name', 'EntryAbility_label'):
                item['value'] = 'OctoSense Home'
        if path == project / 'entry/src/main/resources/base/element/string.json':
            reasons = {'camera_reason': 'Use the camera when you open Camera.',
                       'microphone_reason': 'Record sound when you record a video.',
                       'gallery_reason': 'Save photos and videos to your library.'}
            existing = {item['name'] for item in value['string']}
            value['string'].extend({'name': key, 'value': text} for key, text in reasons.items() if key not in existing)
        path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n')
    build_path = project / 'build-profile.json5'
    build = read_json5(build_path)
    build['app']['signingConfigs'] = configs
    build['app']['products'][0]['compatibleSdkVersion'] = args.compatible_sdk
    # Set restrictive permissions before writing signing credentials to disk.
    build_path.chmod(0o600)
    build_path.write_text(json.dumps(build, indent=2) + '\n')
    try:
        subprocess.run(command + ['build'] + cargo_args, cwd=home, env=env, check=True)
    finally:
        # Do not leave signing passwords in the generated workspace.
        build['app']['signingConfigs'] = []
        build_path.write_text(json.dumps(build, indent=2) + '\n')
    hap = project / 'entry/build/default/outputs/default/makepad-default-signed.hap'
    variant = 'ohos-validation' if args.remote_port else 'ohos'
    if args.studio_tools:
        variant += '-studio-tools'
    elif args.dev_mode:
        variant += '-dev'
    if args.portable_hap:
        variant += '-portable'
    output = ROOT / 'out/home' / variant
    output.mkdir(parents=True, exist_ok=True)
    shutil.copy2(hap, output / 'OctoSenseHome.hap')
    receipt = {
        'schema_version': 1, 'variant': 'ohos', 'bundle_id': args.bundle_id,
        'validation_remote': bool(args.remote_port),
        'dev_mode': args.dev_mode, 'forward_launch_parameters': args.forward_launch_parameters,
        'portable_hap': args.portable_hap,
        'source_revision': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
        'source_dirty': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True)),
        'packager': str(args.packager),
        'profile_sha256': hashlib.sha256(profile).hexdigest(),
        'hap_sha256': hashlib.sha256(hap.read_bytes()).hexdigest(),
        'runtime': json.loads((REPO / 'native-runtime.lock.json').read_text()),
        'runtime_patches': json.loads((REPO / 'runtime-patches.lock.json').read_text()),
    }
    (output / 'build.json').write_text(json.dumps(receipt, indent=2) + '\n')
    print('Built Home HAP:', output / 'OctoSenseHome.hap')


if __name__ == '__main__':
    main()
