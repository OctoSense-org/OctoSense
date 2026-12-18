#!/usr/bin/env python3
"""Build a signed DevEco Home HAP or an unsigned OpenHarmony 7 package."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import zipfile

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


def stage_home_resources(project):
    # Makepad copies all of phone/resources into the generated rawfile tree,
    # including Android Java sources and Apple packaging metadata.
    staged = project / 'entry/src/main/resources/rawfile/makepad/octosense_home/resources'
    for name in ('android', 'apple'):
        path = staged / name
        if path.is_dir() and path.resolve().is_relative_to(project.resolve()):
            shutil.rmtree(path)


def stage_unsigned_project(project):
    """Adapt the generated DevEco project for the public OpenHarmony 7 SDK."""
    path = project / 'build-profile.json5'
    build = read_json5(path)
    build['app']['signingConfigs'] = []
    product = build['app']['products'][0]
    product.pop('signingConfig', None)
    # Hvigor uses strings from API 26 onwards. The keyboard bridge uses API 23.
    product.update(runtimeOS='OpenHarmony', compileSdkVersion='26.0.0',
                   targetSdkVersion='26.0.0', compatibleSdkVersion=23)
    path.write_text(json.dumps(build, indent=2) + '\n')
    path = project / 'entry/src/main/module.json5'
    manifest = read_json5(path)
    manifest['module']['deviceTypes'] = ['default']
    path.write_text(json.dumps(manifest, indent=2) + '\n')
    for path in (project / 'hvigor/hvigor-config.json5', project / 'oh-package.json5'):
        package = read_json5(path)
        package['modelVersion'] = '6.0.0'
        path.write_text(json.dumps(package, indent=2) + '\n')
    # Resolve the template's sole local ArkTS dependency without an ohpm install.
    modules = project / 'entry/oh_modules'
    modules.mkdir(exist_ok=True)
    link = modules / 'libmakepad.so'
    target = Path('../src/main/cpp/types/libentry')
    if not link.is_symlink() or link.readlink() != target:
        link.symlink_to(target)


def verify_unsigned_hap(hap, bundle_id):
    # Hvigor can succeed even when the native module or a crate's resources
    # were omitted during Makepad dependency discovery.
    with zipfile.ZipFile(hap) as archive:
        for name in ('libs/arm64-v8a/libmakepad.so', 'ets/modules.abc',
                     'resources/rawfile/makepad/octosense_home/resources/settings/settings.splash',
                     'resources/rawfile/makepad/octosense_shell/resources/icons/apps/studio.svg'):
            if name not in archive.namelist() or not archive.getinfo(name).file_size:
                raise ValueError(f'Missing or empty HAP payload: {name}')
        manifest = json.loads(archive.read('module.json'))
        if manifest['app']['bundleName'] != bundle_id or manifest['module']['mainElement'] != 'EntryAbility':
            raise ValueError('Unexpected Home identity or entry point')


def arguments():
    p = argparse.ArgumentParser(description=__doc__)
    sdk_choice = p.add_mutually_exclusive_group(required=True)
    sdk_choice.add_argument('--deveco-home', type=Path)
    sdk_choice.add_argument('--unsigned-sdk', type=Path,
                            help='Public OpenHarmony 7 SDK directory named 26.0.0. Builds a portable unsigned HAP.')
    p.add_argument('--hvigor-modules', type=Path, help='node_modules with Hvigor and its OpenHarmony plugin')
    p.add_argument('--signing-config', type=Path,
                   help='External JSON array of existing DevEco signingConfigs; never printed')
    p.add_argument('--bundle-id', default='dev.makepad.octosense')
    p.add_argument('--packager', required=True, type=Path)
    p.add_argument('--compatible-sdk', help='DevEco compatible SDK (default: 6.0.1(21))')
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
    for name in ('deveco_home', 'signing_config', 'packager', 'unsigned_sdk', 'hvigor_modules'):
        path = getattr(args, name)
        if path is not None:
            setattr(args, name, path.expanduser().resolve())
    if args.remote_port is not None and not 1024 <= args.remote_port <= 65535:
        p.error('--remote-port must be between 1024 and 65535')
    if not re.fullmatch(r'[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)+', args.bundle_id):
        p.error('Invalid bundle ID')
    args.dev_mode = args.forward_launch_parameters or args.studio_tools
    if args.dev_mode and args.bundle_id == 'dev.makepad.octosense':
        if args.studio_tools:
            p.error('A --studio-tools build includes developer options and needs a separate --bundle-id')
        p.error('A --dev-mode build takes launch-time test hooks; give it a separate --bundle-id')
    if args.unsigned_sdk:
        if args.signing_config or args.compatible_sdk:
            p.error('--unsigned-sdk cannot use --signing-config or --compatible-sdk')
        components = ('native', 'ets', 'js', 'toolchains')
        if args.unsigned_sdk.name != '26.0.0' or not all((args.unsigned_sdk / c).is_dir() for c in components):
            p.error('--unsigned-sdk requires native, ets, js and toolchains in a 26.0.0 directory')
        modules = ('@ohos/hvigor/bin/hvigor.js', '@ohos/hvigor-ohos-plugin/package.json')
        if not args.hvigor_modules or not all((args.hvigor_modules / name).is_file() for name in modules):
            p.error('--unsigned-sdk requires --hvigor-modules with @ohos/hvigor and @ohos/hvigor-ohos-plugin')
        if not shutil.which('node'):
            p.error('Node.js is required for --unsigned-sdk')
        if not os.environ.get('JAVA_HOME'):
            p.error('Set JAVA_HOME to a JDK 21 installation for --unsigned-sdk')
        args.portable_hap = True
    elif not args.signing_config or args.hvigor_modules:
        p.error('--deveco-home requires --signing-config and uses its own Hvigor')
    return args


def signing_inputs(args):
    if args.signing_config.is_relative_to(REPO):
        raise SystemExit('Keep signing configuration outside the checkout')
    configs = json.loads(args.signing_config.read_text())
    default = next((c for c in configs if c['name'] == 'default'), None)
    if default is None:
        raise SystemExit('Signing configuration must contain a "default" entry')
    material = default['material']
    for name in ('profile', 'certpath', 'storeFile'):
        path = Path(material[name]).expanduser().resolve()
        if not path.is_file() or path.is_relative_to(REPO):
            raise SystemExit('Signing material must exist outside the checkout')
        material[name] = str(path)
    # A profile authorizes one bundle ID. Do not silently substitute another
    # installed application's identity to make a signing failure disappear.
    profile = subprocess.run(['openssl', 'cms', '-verify', '-inform', 'DER', '-in', material['profile'],
                              '-noverify'], check=True, capture_output=True).stdout
    if json.loads(profile)['bundle-info']['bundle-name'] != args.bundle_id:
        raise SystemExit('Signing profile does not authorize --bundle-id')
    return configs, profile


def main():
    args = arguments()
    home = REPO / 'phone'
    if args.unsigned_sdk:
        # The pinned packager locates Clang under a DevEco-style SDK root.
        sdk = args.unsigned_sdk
        sdk_key = hashlib.sha256(os.fsencode(sdk)).hexdigest()[:16]
        deveco = home / 'target' / f'public-sdk-{sdk_key}'
        link = deveco / 'sdk/default/openharmony'
        link.parent.mkdir(parents=True, exist_ok=True)
        if not link.exists():
            link.symlink_to(sdk, target_is_directory=True)
        java_home = Path(os.environ['JAVA_HOME'])
    else:
        configs, profile = signing_inputs(args)
        deveco = args.deveco_home
        sdk = deveco / 'sdk/default/openharmony'
        java_home = deveco / 'jbr/Contents/Home'
    cmake = sdk / 'native/build-tools/cmake/bin'
    if not (cmake / 'cmake').is_file() or not args.packager.is_file():
        raise SystemExit('Existing SDK CMake and cargo-makepad are required')
    subprocess.run(['python3', str(REPO / 'tools/setup.py'), '--check'], cwd=REPO, check=True)
    env = dict(os.environ, OCTOSENSE_WORKSPACE=str(REPO / '.sources'))
    # OpenHarmony builds a self-contained cdylib (no `-C prefer-dynamic`), so
    # ThinLTO + low codegen-units + symbol stripping work cleanly and shrink
    # libmakepad.so while enabling cross-crate inlining across Makepad + shell.
    env.setdefault('CARGO_PROFILE_RELEASE_LTO', 'thin')
    env.setdefault('CARGO_PROFILE_RELEASE_CODEGEN_UNITS', '4')
    env.setdefault('CARGO_PROFILE_RELEASE_STRIP', 'symbols')
    if not (java_home / 'bin/java').is_file():
        raise SystemExit('A Java runtime is required')
    env['JAVA_HOME'] = str(java_home)
    env['PATH'] = os.pathsep.join([str(java_home / 'bin'), str(cmake), env.get('PATH', '')])
    if args.unsigned_sdk:
        # Native dependencies cache absolute compiler paths. Reusing DevEco's
        # CMake cache with a public SDK can reset the target to the host OS.
        env['CARGO_TARGET_DIR'] = str(deveco / 'target')
    else:
        env.pop('CARGO_TARGET_DIR', None)
    env.pop('MAKEPAD_REMOTE', None)
    if args.remote_port:
        env['MAKEPAD_REMOTE'] = str(args.remote_port)
    cargo_args = ['-p', 'octosense-home', '--release', '--locked']
    if args.dev_mode:
        cargo_args += ['--features', 'dev-mode']
    if args.offline:
        cargo_args.append('--offline')
        # Resource discovery invokes a separate cargo tree via the packager.
        env['CARGO_NET_OFFLINE'] = 'true'
    command = [str(args.packager), 'makepad', 'ohos', '--deveco-home=' + str(deveco), '--arch=aarch64']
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
    if args.unsigned_sdk:
        stage_home_resources(project)
        stage_unsigned_project(project)
        env.update(OHOS_BASE_SDK_HOME=str(sdk.parent), NODE_PATH=str(args.hvigor_modules))
        subprocess.run(['node', str(args.hvigor_modules / '@ohos/hvigor/bin/hvigor.js'),
                        'assembleHap', '--mode', 'module', '-p', 'product=default',
                        '-p', 'buildMode=release', '--no-daemon'], cwd=project, env=env, check=True)
        hap = project / 'entry/build/default/outputs/default/makepad-default-unsigned.hap'
        verify_unsigned_hap(hap, args.bundle_id)
        record_build(args, hap, None)
    else:
        sign_project(project, configs, args.compatible_sdk or '6.0.1(21)', command + ['build'] + cargo_args, env)
        hap = project / 'entry/build/default/outputs/default/makepad-default-signed.hap'
        record_build(args, hap, profile)


def sign_project(project, configs, compatible_sdk, command, env):
    build_path = project / 'build-profile.json5'
    build = read_json5(build_path)
    build['app']['signingConfigs'] = configs
    build['app']['products'][0]['compatibleSdkVersion'] = compatible_sdk
    # Set restrictive permissions before writing signing credentials to disk.
    build_path.chmod(0o600)
    build_path.write_text(json.dumps(build, indent=2) + '\n')
    try:
        subprocess.run(command, cwd=REPO / 'phone', env=env, check=True)
    finally:
        # Do not leave signing passwords in the generated workspace.
        build['app']['signingConfigs'] = []
        build_path.write_text(json.dumps(build, indent=2) + '\n')


def record_build(args, hap, profile):
    variant = 'ohos-validation' if args.remote_port else 'ohos'
    if args.studio_tools:
        variant += '-studio-tools'
    elif args.dev_mode:
        variant += '-dev'
    if args.portable_hap:
        variant += '-portable'
    if args.unsigned_sdk:
        variant += '-unsigned'
    output = ROOT / 'out/home' / variant
    output.mkdir(parents=True, exist_ok=True)
    artifact = output / ('OctoSenseHome-unsigned.hap' if args.unsigned_sdk else 'OctoSenseHome.hap')
    shutil.copy2(hap, artifact)
    receipt = {
        'schema_version': 1, 'variant': 'ohos', 'bundle_id': args.bundle_id,
        'validation_remote': bool(args.remote_port),
        'dev_mode': args.dev_mode, 'forward_launch_parameters': args.forward_launch_parameters,
        'portable_hap': args.portable_hap,
        'source_revision': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
        'source_dirty': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True)),
        'packager': str(args.packager),
        'profile_sha256': hashlib.sha256(profile).hexdigest() if profile is not None else None,
        'hap_sha256': hashlib.sha256(hap.read_bytes()).hexdigest(),
        'runtime': json.loads((REPO / 'native-runtime.lock.json').read_text()),
        'runtime_patches': json.loads((REPO / 'runtime-patches.lock.json').read_text()),
    }
    if args.unsigned_sdk:
        receipt.update(signed=False, sdk='OpenHarmony 26.0.0')
    (output / 'build.json').write_text(json.dumps(receipt, indent=2) + '\n')
    print('Built Home HAP:', artifact)


if __name__ == '__main__':
    main()
