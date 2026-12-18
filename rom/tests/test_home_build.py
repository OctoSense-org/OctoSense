import configparser
import contextlib
from datetime import datetime, timezone
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


build = load("build_home", "scripts/build-home.py")
stage = load("stage_home", "scripts/stage-home.py")
ohos = load("build_home_ohos", "scripts/build-home-ohos.py")


class OpenHarmonyIconTests(unittest.TestCase):
    def test_product_icons_replace_the_template_on_every_build(self):
        self.assertTrue(callable(getattr(ohos, "stage_app_icons", None)), "Home must replace Makepad's template icons")
        with tempfile.TemporaryDirectory() as temp:
            project = Path(temp)
            app_media = project / "AppScope/resources/base/media"
            entry_media = project / "entry/src/main/resources/base/media"
            source = ROOT.parent / "phone/ohos/icons"
            for base, names in ((app_media, ("app_icon.png",)),
                                (entry_media, ("foreground.png", "background.png", "startIcon.png"))):
                base.mkdir(parents=True)
                for name in names:
                    (base / name).write_bytes(b"framework placeholder")
            (entry_media / "unrelated.png").write_bytes(b"keep")
            for _ in range(2):
                ohos.stage_app_icons(project, ROOT.parent / "phone")
                for base, mapping in ((app_media, {"app_icon.png": "app_icon.png"}),
                                      (entry_media, {"foreground.png": "foreground.png", "background.png": "background.png",
                                                     "startIcon.png": "app_icon.png"})):
                    for target, name in mapping.items():
                        self.assertEqual((base / target).read_bytes(), (source / name).read_bytes())
            self.assertEqual((entry_media / "unrelated.png").read_bytes(), b"keep")


class OpenHarmonyResourceTests(unittest.TestCase):
    def test_staged_home_drops_other_platforms_and_keeps_shared_resources(self):
        with tempfile.TemporaryDirectory() as temp:
            project = Path(temp)
            raw = project / 'entry/src/main/resources/rawfile/makepad'
            home = raw / 'octosense_home/resources'
            for name in ('android/java/Client.java', 'apple/Info.plist', 'settings/icon.svg'):
                path = home / name
                path.parent.mkdir(parents=True)
                path.touch()
            ohos.stage_home_resources(project)
            self.assertFalse((home / 'android').exists())
            self.assertFalse((home / 'apple').exists())
            self.assertTrue((home / 'settings/icon.svg').is_file())


class OpenHarmonyKeyboardTests(unittest.TestCase):
    def test_system_hide_allows_the_next_keyboard_request(self):
        bridge = Path("entry/src/main/ets/makepad/makepad.ets")
        template = ROOT.parent / ".sources/makepad/tools/open_harmony/deveco" / bridge
        if not template.is_file():
            self.skipTest("Run tools/setup.py to prepare the pinned OpenHarmony bridge")
        with tempfile.TemporaryDirectory() as temp:
            staged = Path(temp) / bridge
            staged.parent.mkdir(parents=True)
            # An unrelated edit can shift the callback in a new Makepad pin.
            staged.write_text("// template header\n" + template.read_text())
            ohos.stage_keyboard(Path(temp), ROOT.parent / "phone")
            source = staged.read_text()
            self.assertIn("handleInsertTextEvent(text)", source)
            self.assertNotRegex(source, r"console\.\w+\([^\n]*\btext\b")
            self.assertIn("if (this.keyboardWanted) { return; }", source)
            self.assertRegex(source, r"if \(state == inputMethod\.KeyboardStatus\.HIDE\) \{\s*"
                                     r"this\.keyboardWanted = false;\s*"
                                     r"this\.xComponentContext\?\.handleKeyboardStatus\(false, 0\);")


class OpenHarmonyWindowTests(unittest.TestCase):
    def test_full_screen_decor_is_hidden_after_loading_before_reporting_insets(self):
        with tempfile.TemporaryDirectory() as temp:
            project = Path(temp)
            ohos.stage_entry_ability(project, ROOT.parent / "phone", False)
            source = (project / "entry/src/main/ets/entryability/EntryAbility.ets").read_text()
            # The window API only accepts decoration changes once content has loaded.
            load = source.index("windowStage.loadContent(")
            success = source.index("return;", load)  # Past the load error branch.
            report = source.index("this.reportAvoidArea?.();", success)
            self.assertRegex(source[success:report],
                             r"if \(mainWindow\.getWindowStatus\(\) === window\.WindowStatusType\.FULL_SCREEN\) \{\s*"
                             r"mainWindow\.setWindowDecorVisible\(false\);")
            self.assertIn("setSpecificSystemBarEnabled('status', true)", source)
            self.assertIn("setSpecificSystemBarEnabled('navigationIndicator', true)", source)


class OpenHarmonyLaunchParameterTests(unittest.TestCase):
    """Any app can start Home's exported ability with parameters, and Makepad
    turns each `makepad.*` one into environment variables. Only --dev-mode
    passes them on."""

    def test_the_product_ability_forwards_none_by_default(self):
        source = (ROOT.parent / "phone/ohos/EntryAbility.ets").read_text()
        self.assertEqual(source.count(ohos.FORWARD_LAUNCH_PARAMETERS), 1)
        self.assertLess(source.index("if (FORWARD_LAUNCH_PARAMETERS)"), source.index("want.parameters"),
                        "the parameters are read only behind the switch")

    def test_only_a_dev_mode_build_forwards_them(self):
        with tempfile.TemporaryDirectory() as temp:
            project = Path(temp)
            staged = project / "entry/src/main/ets/entryability/EntryAbility.ets"
            ohos.stage_entry_ability(project, ROOT.parent / "phone", False)
            self.assertEqual(staged.read_text(), (ROOT.parent / "phone/ohos/EntryAbility.ets").read_text())
            ohos.stage_entry_ability(project, ROOT.parent / "phone", True)
            text = staged.read_text()
            self.assertIn("const FORWARD_LAUNCH_PARAMETERS: boolean = true;", text)
            self.assertNotIn(ohos.FORWARD_LAUNCH_PARAMETERS, text)

    def test_studio_tools_require_a_separate_bundle_and_exclude_test_hooks(self):
        argv = ["build-home-ohos.py", "--deveco-home", "/deveco", "--signing-config", "/private/signing.json",
                "--packager", "/tools/cargo-makepad", "--studio-tools"]
        for extra, reason in (([], "separate --bundle-id"),
                              (["--dev-mode", "--bundle-id", "dev.example.studio"], "not allowed with argument")):
            with self.subTest(extra=extra), mock.patch.object(sys, "argv", argv + extra), \
                    contextlib.redirect_stderr(io.StringIO()) as err:
                with self.assertRaises(SystemExit):
                    ohos.main()
                self.assertIn(reason, err.getvalue())

    def test_studio_tools_compile_the_development_feature_without_launch_parameters(self):
        # Exercise the signed build pipeline with a staged project and no device,
        # credentials, SDK or compiler. Inspect both packager invocations and the HAP receipt.
        for options, folder, development, forwarding in (
                ([], "ohos", False, False),
                (["--studio-tools"], "ohos-studio-tools", True, False),
                (["--dev-mode"], "ohos-dev", True, True)):
            with self.subTest(options=options), tempfile.TemporaryDirectory() as temp:
                base = Path(temp)
                repo = base / "repo"
                project = repo / "phone/target/makepad-open-harmony/octosense_home"
                files = {
                    "repo/phone/ohos/EntryAbility.ets": (ROOT.parent / "phone/ohos/EntryAbility.ets").read_text(),
                    "repo/native-runtime.lock.json": "{}", "repo/runtime-patches.lock.json": "{}",
                    "sdk/default/openharmony/native/build-tools/cmake/bin/cmake": "",
                    "jbr/Contents/Home/bin/java": "", "cargo-makepad": "",
                }
                for name, value in files.items():
                    (base / name).parent.mkdir(parents=True, exist_ok=True)
                    (base / name).write_text(value)
                for name, value in {
                    "AppScope/app.json5": '{"app":{}}',
                    "AppScope/resources/base/element/string.json": '{"string":[]}',
                    "build-profile.json5": '{"app":{"products":[{}]}}',
                    "entry/build/default/outputs/default/makepad-default-signed.hap": "test",
                }.items():
                    (project / name).parent.mkdir(parents=True, exist_ok=True)
                    (project / name).write_text(value)
                bundle = "dev.example.studio"
                signer = base / "signing.json"
                material = {k: str(signer) for k in ("profile", "certpath", "storeFile")}
                signer.write_text(json.dumps([{"name": "default", "material": material}]))
                argv = ["build-home-ohos.py", "--deveco-home", temp, "--signing-config", str(signer),
                        "--packager", str(base / "cargo-makepad"), "--bundle-id", bundle, *options]
                with mock.patch.object(sys, "argv", argv), mock.patch.object(ohos, "REPO", repo), \
                        mock.patch.object(ohos, "ROOT", repo / "rom"), mock.patch.object(ohos, "stage_app_icons"), \
                        mock.patch.object(ohos.shutil, "copytree"), mock.patch.object(ohos.subprocess, "run") as run, \
                        mock.patch.object(ohos.subprocess, "check_output", return_value=""), \
                        contextlib.redirect_stdout(io.StringIO()):
                    run.return_value.stdout = json.dumps({"bundle-info": {"bundle-name": bundle}}).encode()
                    ohos.main()
                commands = [call.args[0] for call in run.call_args_list if "makepad" in call.args[0]]
                self.assertEqual(len(commands), 2)
                for cmd in commands:
                    self.assertIn("--release", cmd)
                    self.assertEqual(cmd[-2:] == ["--features", "dev-mode"], development)
                entry = (project / "entry/src/main/ets/entryability/EntryAbility.ets").read_text()
                self.assertEqual(ohos.FORWARD_LAUNCH_PARAMETERS in entry, not forwarding)
                receipt = json.loads((repo / "rom/out/home" / folder / "build.json").read_text())
                self.assertIs(receipt["dev_mode"], development)
                self.assertIs(receipt["forward_launch_parameters"], forwarding)

    def test_portable_hap_keeps_camera_and_uses_gallery_dialog(self):
        with tempfile.TemporaryDirectory() as temp:
            project = Path(temp)
            path = project / "entry/src/main/module.json5"
            path.parent.mkdir(parents=True)
            path.write_text('{"module":{"requestPermissions":['
                            '{"name":"ohos.permission.CAMERA","usedScene":{"when":"inuse"}},'
                            '{"name":"ohos.permission.WRITE_IMAGEVIDEO"}]}}')
            ohos.stage_portable_module(project)
            module = ohos.read_json5(path)["module"]
            self.assertTrue(module["compressNativeLibs"])
            self.assertEqual(module["requestPermissions"], [
                {"name": "ohos.permission.CAMERA", "usedScene": {"when": "inuse"}}])

    def test_a_dev_mode_build_needs_its_own_bundle_id(self):
        argv = ["build-home-ohos.py", "--deveco-home", "/deveco", "--signing-config", "/private/signing.json",
                "--packager", "/tools/cargo-makepad", "--dev-mode"]
        with mock.patch.object(sys, "argv", argv), contextlib.redirect_stderr(io.StringIO()) as err, \
                self.assertRaises(SystemExit):
            ohos.main()
        self.assertIn("separate --bundle-id", err.getvalue())


class OpenHarmonyUnsignedTests(unittest.TestCase):
    def test_portable_studio_build_is_unsigned_without_launch_hooks(self):
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp).resolve()
            repo = base / 'repo'
            sdk = base / '26.0.0'
            modules = base / 'node_modules'
            project = repo / 'phone/target/makepad-open-harmony/octosense_home'
            for component in ('native', 'ets', 'js', 'toolchains'):
                (sdk / component).mkdir(parents=True)
            for path in (base / 'bin/java', base / 'cargo-makepad', sdk / 'native/build-tools/cmake/bin/cmake',
                         modules / '@ohos/hvigor/bin/hvigor.js', modules / '@ohos/hvigor-ohos-plugin/package.json'):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            for path, contents in {
                repo / 'phone/ohos/EntryAbility.ets': (ROOT.parent / 'phone/ohos/EntryAbility.ets').read_text(),
                repo / 'native-runtime.lock.json': '{}', repo / 'runtime-patches.lock.json': '{}',
                project / 'AppScope/app.json5': '{"app":{}}',
                project / 'AppScope/resources/base/element/string.json': '{"string":[]}',
                project / 'entry/src/main/module.json5': '{"module":{"requestPermissions":[]}}',
                project / 'build-profile.json5': '{"app":{"products":[{}]}}',
                project / 'hvigor/hvigor-config.json5': '{}', project / 'oh-package.json5': '{}',
            }.items():
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(contents)
            bundle = 'dev.test.studio'
            output = project / 'entry/build/default/outputs/default/makepad-default-unsigned.hap'
            output.parent.mkdir(parents=True)
            output.write_bytes(b'unsigned')
            argv = ['build-home-ohos.py', '--unsigned-sdk', str(sdk), '--hvigor-modules', str(modules),
                    '--packager', str(base / 'cargo-makepad'), '--bundle-id', bundle, '--studio-tools', '--offline']
            with mock.patch.object(sys, 'argv', argv), mock.patch.object(ohos, 'REPO', repo), \
                    mock.patch.object(ohos, 'ROOT', repo / 'rom'), mock.patch.object(ohos, 'stage_app_icons'), \
                    mock.patch.dict(ohos.os.environ, JAVA_HOME=str(base), MAKEPAD_REMOTE='1234'), \
                    mock.patch.object(ohos.shutil, 'which', return_value='node'), mock.patch.object(ohos.shutil, 'copytree'), \
                    mock.patch.object(ohos.subprocess, 'run') as run, mock.patch.object(ohos, 'verify_unsigned_hap') as verify, \
                    mock.patch.object(ohos.subprocess, 'check_output', return_value=''), contextlib.redirect_stdout(io.StringIO()):
                ohos.main()
            verify.assert_called_once_with(output, bundle)
            makepad, = [c for c in run.call_args_list if 'makepad' in c.args[0]]
            self.assertIn('dev-mode', makepad.args[0])
            self.assertNotIn('MAKEPAD_REMOTE', makepad.kwargs['env'])
            self.assertEqual(makepad.kwargs['env']['CARGO_NET_OFFLINE'], 'true')
            self.assertIn('assembleHap', run.call_args.args[0])
            self.assertEqual(run.call_args.kwargs['env']['OHOS_BASE_SDK_HOME'], str(sdk.parent))
            dest = repo / 'rom/out/home/ohos-studio-tools-portable-unsigned'
            self.assertEqual((dest / 'OctoSenseHome-unsigned.hap').read_bytes(), b'unsigned')
            receipt = json.loads((dest / 'build.json').read_text())
            self.assertTrue(receipt['dev_mode'])
            self.assertFalse(receipt['forward_launch_parameters'])
            self.assertFalse(receipt['signed'])
            self.assertIsNone(receipt['profile_sha256'])

    def test_public_sdk_uses_openharmony_and_an_unsigned_entry(self):
        with tempfile.TemporaryDirectory() as temp:
            project = Path(temp)
            files = {
                'entry/src/main/module.json5': {'module': {'deviceTypes': ['phone'], 'compressNativeLibs': True}},
                'build-profile.json5': {'app': {'products': [{'name': 'default', 'signingConfig': 'default',
                                                             'runtimeOS': 'HarmonyOS'}], 'signingConfigs': []}},
                'hvigor/hvigor-config.json5': {'modelVersion': '5.0.0'},
                'oh-package.json5': {'modelVersion': '5.0.0'},
            }
            for name, data in files.items():
                path = project / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(json.dumps(data))
            (project / 'entry/src/main/cpp/types/libentry').mkdir(parents=True)
            ohos.stage_unsigned_project(project)
            ohos.stage_unsigned_project(project)  # Reuse a generated project on a second build.
            app = ohos.read_json5(project / 'build-profile.json5')['app']
            self.assertEqual(app['signingConfigs'], [])
            self.assertEqual(app['products'], [{'name': 'default', 'runtimeOS': 'OpenHarmony',
                                               'compileSdkVersion': '26.0.0', 'targetSdkVersion': '26.0.0',
                                               'compatibleSdkVersion': 23}])
            module = ohos.read_json5(project / 'entry/src/main/module.json5')['module']
            self.assertEqual(module['deviceTypes'], ['default'])
            self.assertTrue(module['compressNativeLibs'])
            self.assertTrue((project / 'entry/oh_modules/libmakepad.so').is_dir())

    def test_unsigned_requires_the_native_library_arkts_and_app_resources(self):
        with tempfile.TemporaryDirectory() as temp:
            hap = Path(temp) / 'probe.hap'
            with zipfile.ZipFile(hap, 'w') as archive:
                archive.writestr('ets/modules.abc', b'compiled')
            with self.assertRaisesRegex(ValueError, 'libmakepad'):
                ohos.verify_unsigned_hap(hap, 'dev.makepad.octosense.studio')
            with zipfile.ZipFile(hap, 'a') as archive:
                archive.writestr('libs/arm64-v8a/libmakepad.so', b'native')
                archive.writestr('module.json', json.dumps({
                    'app': {'bundleName': 'dev.makepad.octosense.studio'},
                    'module': {'mainElement': 'EntryAbility'},
                }))
            with self.assertRaisesRegex(ValueError, 'settings.splash'):
                ohos.verify_unsigned_hap(hap, 'dev.makepad.octosense.studio')
            with zipfile.ZipFile(hap, 'a') as archive:
                archive.writestr('resources/rawfile/makepad/octosense_home/resources/settings/settings.splash', b'app')
            with self.assertRaisesRegex(ValueError, 'studio.svg'):
                ohos.verify_unsigned_hap(hap, 'dev.makepad.octosense.studio')
            with zipfile.ZipFile(hap, 'a') as archive:
                archive.writestr('resources/rawfile/makepad/octosense_shell/resources/icons/apps/studio.svg', b'icon')
            ohos.verify_unsigned_hap(hap, 'dev.makepad.octosense.studio')
            with self.assertRaisesRegex(ValueError, 'identity'):
                ohos.verify_unsigned_hap(hap, 'dev.makepad.octosense')

    def test_unsigned_rejects_missing_plugin_before_compilation(self):
        with tempfile.TemporaryDirectory() as temp:
            sdk = Path(temp) / '26.0.0'
            for component in ('native', 'ets', 'js', 'toolchains'):
                (sdk / component).mkdir(parents=True)
            cli = Path(temp) / '@ohos/hvigor/bin/hvigor.js'
            cli.parent.mkdir(parents=True)
            cli.touch()
            argv = ['build-home-ohos.py', '--unsigned-sdk', str(sdk), '--packager', '/tool',
                    '--hvigor-modules', temp]
            with mock.patch.object(sys, 'argv', argv), contextlib.redirect_stderr(io.StringIO()) as err, \
                    self.assertRaises(SystemExit):
                ohos.arguments()
            self.assertIn('hvigor-ohos-plugin', err.getvalue())

    def test_unsigned_and_signing_inputs_cannot_mix(self):
        argv = ['build-home-ohos.py', '--unsigned-sdk', '/sdk', '--packager', '/tool',
                '--signing-config', '/private/profile.json']
        with mock.patch.object(sys, 'argv', argv), contextlib.redirect_stderr(io.StringIO()) as err, \
                self.assertRaises(SystemExit):
            ohos.main()
        self.assertIn('cannot use --signing-config', err.getvalue())


class OpenHarmonySigningTests(unittest.TestCase):
    def test_deveco_still_requires_an_explicit_profile(self):
        argv = ['build-home-ohos.py', '--deveco-home', '/deveco', '--packager', '/tool']
        with mock.patch.object(sys, 'argv', argv), contextlib.redirect_stderr(io.StringIO()) as err, \
                self.assertRaises(SystemExit):
            ohos.arguments()
        self.assertIn('requires --signing-config', err.getvalue())

    def test_deveco_clears_the_signing_config_on_failure(self):
        with tempfile.TemporaryDirectory() as temp:
            project = Path(temp)
            path = project / 'build-profile.json5'
            path.write_text('{"app":{"products":[{}]}}')
            configs = [{'name': 'default', 'material': {'storePassword': 'fixture'}}]

            def fail(*args, **kwargs):
                self.assertEqual(ohos.read_json5(path)['app']['signingConfigs'], configs)
                self.assertEqual(path.stat().st_mode & 0o777, 0o600)
                raise RuntimeError('test failure')

            with mock.patch.object(ohos.subprocess, 'run', side_effect=fail), \
                    self.assertRaisesRegex(RuntimeError, 'test failure'):
                ohos.sign_project(project, configs, '6.0.1(21)', ['packager'], {})
            self.assertEqual(ohos.read_json5(path)['app']['signingConfigs'], [])
            self.assertNotIn('fixture', path.read_text())


class BuildTests(unittest.TestCase):
    def args(self, *extra):
        return build.arguments(["--sdk", "/sdk with spaces", "--android-sdk", "/android", *extra])

    def test_standalone_requires_an_explicit_signer_choice(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.args("--variant", "standalone")

    def test_rom_rejects_development_signing(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.args("--variant", "rom", "--development")

    def test_rom_requires_both_signing_inputs(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.args("--variant", "rom", "--sign-key", "/keys/platform.pk8")

    def test_outputs_are_separate_and_builds_do_not_deploy(self):
        ordinary = self.args("--variant", "standalone", "--development", "--offline")
        rom = self.args("--variant", "rom", "--sign-key", "/keys/platform.pk8", "--sign-cert", "/keys/platform.x509.pem")
        self.assertNotEqual(ordinary.output, rom.output)
        steps = build.build_plan(ordinary)
        commands = [command for _, command in steps]
        self.assertEqual(steps[-1][0], ROOT.parent / "phone")
        self.assertIn("--sdk-path=/sdk with spaces", commands[-1])
        self.assertIn("--no-sign", commands[-1])
        self.assertTrue(all("--offline" in c for c in commands[1:] if c[0] != "git"))
        self.assertFalse(any(c[:2] == ["git", "fetch"] for c in commands), "offline builds fetch nothing")
        self.assertFalse(any("adb" in c or "fastboot" in c for c in commands))
        self.assertFalse(any("OctoSense-mobile" in arg for c in commands for arg in c))

    def test_developer_options_are_separate_from_signing_and_keep_release_optimization(self):
        release_signer = ["--sign-key", "/keys/platform.pk8", "--sign-cert", "/keys/platform.x509.pem"]
        for signer in (["--development"], release_signer + ["--package-name", "dev.makepad.octosense.studio"]):
            with self.subTest(signer=signer[0]):
                ordinary = self.args("--variant", "standalone", *signer)
                developer = self.args("--variant", "standalone", *signer, "--dev-mode")
                normal_plan, dev_plan = build.build_plan(ordinary), build.build_plan(developer)
                self.assertNotIn("dev-mode", normal_plan[-1][1])
                self.assertEqual(dev_plan[:-1], normal_plan[:-1], "kernel, Bridge and packager are unchanged")
                self.assertEqual(dev_plan[-1][1], normal_plan[-1][1] + ["--features", "dev-mode"])
                self.assertIn("--release", dev_plan[-1][1])
                self.assertNotEqual(ordinary.output, developer.output)

    def test_developer_options_never_take_the_installed_homes_identity(self):
        # Developer options under the installed Home's identity and signer would
        # upgrade it in place; so would the ROM channel's platform signer.
        release_signer = ["--sign-key", "/keys/platform.pk8", "--sign-cert", "/keys/platform.x509.pem"]
        for argv in (["--variant", "standalone", *release_signer, "--dev-mode"],
                     ["--variant", "rom", *release_signer, "--dev-mode"],
                     ["--variant", "standalone", "--development", "--package-name", "dev.makepad.octosense.bridge"],
                     ["--variant", "standalone", *release_signer, "--package-name", "dev.makepad.octosense.bridge"]):
            with self.subTest(argv=" ".join(argv)), contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                self.args(*argv)
        self.assertTrue(self.args("--variant", "standalone", "--development", "--dev-mode").dev_mode)
        self.assertTrue(self.args("--variant", "standalone", *release_signer, "--dev-mode",
                                  "--package-name", "dev.makepad.octosense.studio").dev_mode)

    def test_test_package_only_changes_home_and_is_recorded_in_dry_run(self):
        package = "dev.makepad.octosense.studio"
        argv = ["--variant", "standalone", "--development", "--dev-mode", "--package-name", package,
                "--sdk", "/sdk with spaces", "--android-sdk", "/android", "--no-octos-kernel", "--dry-run"]
        with contextlib.redirect_stdout(io.StringIO()) as output:
            build.main(argv)
        plan = json.loads(output.getvalue())
        self.assertTrue(plan["development"])
        self.assertTrue(plan["dev_mode"])
        self.assertEqual(plan["home_package"], package)
        self.assertFalse(plan["installs_or_flashes"])
        self.assertTrue(plan["output"].endswith("standalone-dev-mode/" + package))
        commands = [step["argv"] for step in plan["steps"]]
        self.assertIn("--package-name=" + package, commands[-1])
        self.assertLess(commands[-1].index("--package-name=" + package), commands[-1].index("build"))
        self.assertFalse(any("--package-name=" + package in c for c in commands[:-1]))

    def test_bad_package_names_and_rom_overrides_are_refused(self):
        for package in ("bare", "dev.test/escape", "dev.test..app", "dev.test.$value", "dev.1app"):
            with self.subTest(package=package), contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                self.args("--variant", "standalone", "--development", "--package-name", package)
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.args("--variant", "rom", "--sign-key", "/keys/platform.pk8", "--sign-cert", "/keys/platform.x509.pem",
                      "--package-name", "dev.makepad.octosense.studio")

    def test_receipt_requires_the_requested_apk_identity(self):
        # A test package (--package-name) is the identity verify_pair expects of
        # Home; the Bridge keeps its own. The default identity refuses that pair.
        artifacts = {
            "OctoSenseHome.apk": {"package_name": "dev.makepad.octosense.studio", "version_code": 42,
                                  "version_name": "1", "certificate_sha256": "a" * 64},
            "OctoSenseBridge.apk": {"package_name": "dev.makepad.octosense.bridge", "version_code": 42,
                                    "version_name": "1", "certificate_sha256": "a" * 64},
        }
        studio = self.args("--variant", "standalone", "--development", "--version-code", "42",
                           "--package-name", "dev.makepad.octosense.studio")
        build.verify_pair(artifacts, studio)
        default = self.args("--variant", "standalone", "--development", "--version-code", "42")
        with self.assertRaises(RuntimeError):
            build.verify_pair(artifacts, default)

    def test_existing_packager_skips_tool_compilation(self):
        args = self.args("--variant", "standalone", "--development", "--packager", "/tools/cargo-makepad", "--no-octos-kernel")
        plan = build.build_plan(args)
        self.assertEqual(len(plan), 3)
        self.assertEqual(plan[-1][1][0], "/tools/cargo-makepad")

    def test_release_pair_receives_the_same_explicit_version(self):
        args = self.args("--variant", "standalone", "--development", "--packager", "/tools/cargo-makepad",
                         "--no-octos-kernel", "--version-code", "2026100908", "--version-name", "0.1.0-beta.2")
        plan = build.build_plan(args)
        self.assertIn("-PoctosenseVersionCode=2026100908", plan[-2][1])
        self.assertIn("-PoctosenseVersionName=0.1.0-beta.2", plan[-2][1])
        self.assertIn("--version-code=2026100908", plan[-1][1])
        self.assertIn("--version-name=0.1.0-beta.2", plan[-1][1])

    def test_only_versioned_standalone_release_gets_public_updater_identity(self):
        release = self.args("--variant", "standalone", "--sign-key", "/keys/release.pk8",
                            "--sign-cert", "/keys/release.x509.pem", "--version-name", "0.1.0-beta.3")
        self.assertEqual(build.updater_identity(release), "home-v0.1.0-beta.3")
        for changes in ({"development": True}, {"variant": "rom"}, {"version_name": None},
                        {"version_name": "local-build"}, {"version_name": "01.2.3"},
                        {"version_name": "1.2.3-rc..1"}, {"version_name": "1.2.3-rc.01"}):
            altered = type(release)(**{**vars(release), **changes})
            self.assertEqual(build.updater_identity(altered), "")

    def test_dry_run_exposes_release_tag_without_deploying(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            build.main(["--variant", "standalone", "--sdk", "/sdk", "--android-sdk", "/android",
                        "--sign-key", "/keys/release.pk8", "--sign-cert", "/keys/release.x509.pem",
                        "--no-octos-kernel", "--version-name", "0.1.0-beta.3", "--dry-run"])
        plan = json.loads(output.getvalue())
        self.assertEqual(plan["android_env"]["OCTOSENSE_RELEASE_TAG"], "home-v0.1.0-beta.3")
        self.assertFalse(plan["installs_or_flashes"])

    def test_auto_version_is_resolved_once_before_either_build(self):
        with mock.patch.object(build, "datetime") as clock:
            clock.now.return_value = datetime(2026, 10, 9, 8, 59, 59, tzinfo=timezone.utc)
            args = self.args("--variant", "standalone", "--development", "--no-octos-kernel")
            clock.now.return_value = datetime(2026, 10, 9, 9, 0, 1, tzinfo=timezone.utc)
            plan = build.build_plan(args)
            clock.now.assert_called_once_with(timezone.utc)
        self.assertIn("-PoctosenseVersionCode=2026100908", plan[-2][1])
        self.assertIn("--version-code=2026100908", plan[-1][1])

    def test_version_and_certificate_arguments_reject_malformed_input(self):
        for option, value in (("--version-name", ""), ("--version-name", 'bad"name'),
                              ("--version-name", "bad\nname"), ("--version-code", "2100000000"),
                              ("--expected-signer", "not-a-certificate-digest")):
            with self.subTest(option=option, value=value), contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                self.args("--variant", "standalone", "--development", option, value)

    def test_package_metadata_comes_from_the_actual_apk(self):
        output = "package: name='dev.makepad.octosense.bridge' versionCode='2026100908' versionName='0.1.0-beta.2' platformBuildVersionName='15'\n"
        with mock.patch.object(build.subprocess, "check_output", return_value=output) as command:
            result = build.apk_metadata(Path("/sdk/aapt2"), Path("/out/bridge.pending.apk"), {"LANG": "C"})
        self.assertEqual(result, {"package_name": "dev.makepad.octosense.bridge", "version_code": 2026100908,
                                  "version_name": "0.1.0-beta.2"})
        command.assert_called_once_with(["/sdk/aapt2", "dump", "badging", "/out/bridge.pending.apk"],
                                        env={"LANG": "C"}, text=True)
        with mock.patch.object(build.subprocess, "check_output", return_value="sdkVersion:'26'\n"), self.assertRaises(RuntimeError):
            build.apk_metadata(Path("/sdk/aapt2"), Path("/out/bridge.pending.apk"), {})

    def test_stale_bridge_or_unexpected_signer_is_refused(self):
        args = self.args("--variant", "standalone", "--development", "--version-code", "2026100908",
                         "--version-name", "0.1.0-beta.2", "--expected-signer", "A" * 64)
        artifacts = {
            "OctoSenseHome.apk": {"package_name": "dev.makepad.octosense", "version_code": 2026100908,
                                  "version_name": "0.1.0-beta.2", "certificate_sha256": "a" * 64},
            "OctoSenseBridge.apk": {"package_name": "dev.makepad.octosense.bridge", "version_code": 2026100908,
                                    "version_name": "0.1.0-beta.2", "certificate_sha256": "a" * 64},
        }
        build.verify_pair(artifacts, args)
        for field, value in (("version_code", 1), ("version_name", "1.0.0"),
                             ("package_name", "example.other"), ("certificate_sha256", "b" * 64)):
            altered = {name: dict(item) for name, item in artifacts.items()}
            altered["OctoSenseBridge.apk"][field] = value
            with self.subTest(field=field), self.assertRaises(RuntimeError):
                build.verify_pair(altered, args)
        both_wrong = {name: dict(item, certificate_sha256="b" * 64) for name, item in artifacts.items()}
        with self.assertRaises(RuntimeError):
            build.verify_pair(both_wrong, args)

    def test_the_default_phone_build_bundles_the_pinned_octos_kernel(self):
        args = self.args("--variant", "standalone", "--development")
        steps, kernel = build.kernel_plan(args)
        revision = build.octos_revision()
        commands = [command for _, command in steps]
        self.assertIn(["git", "fetch", "--quiet", "--no-tags", "--depth=1", build.OCTOS_URL, revision], commands)
        self.assertIn(["git", "checkout", "--quiet", "--detach", revision], commands)
        cargo = commands[-1]
        self.assertEqual(cargo[0], "env")
        self.assertTrue(any(arg.startswith("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=/sdk with spaces/ndk/") for arg in cargo))
        self.assertEqual(cargo[cargo.index("cargo"):], ["cargo", "build", "--locked", "--release", "--target",
                                                        "aarch64-linux-android", *build.OCTOS_KERNEL_BUILD])
        self.assertEqual(kernel, build.REPO / ".sources/octos-kernel/target/aarch64-linux-android/release/octos")
        self.assertIn(f"CARGO_TARGET_DIR={build.REPO / '.sources/octos-kernel/target'}", cargo)
        self.assertEqual(build.extra_libs(kernel), f"liboctos.so={kernel}")
        # The kernel is built before the APK that bundles it.
        plan = [command for _, command in build.build_plan(args)]
        self.assertLess(plan.index(cargo), len(plan) - 1)

    def test_a_prebuilt_kernel_or_none(self):
        steps, kernel = build.kernel_plan(self.args("--variant", "standalone", "--development", "--octos-kernel", "/k/octos"))
        self.assertEqual((steps, kernel), ([], Path("/k/octos")))
        steps, kernel = build.kernel_plan(self.args("--variant", "standalone", "--development", "--no-octos-kernel"))
        self.assertEqual((steps, kernel), ([], None))
        self.assertIsNone(build.extra_libs(None))
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.args("--variant", "standalone", "--development", "--octos-kernel", "/k/octos", "--no-octos-kernel")

    def test_the_octos_revision_is_the_one_cargo_lock_pins(self):
        with tempfile.TemporaryDirectory() as temp:
            lock = Path(temp) / "Cargo.lock"
            rev = "6ad76e5c1e659bdf10ec05ae869428b48edccf7f"
            lock.write_text(f'[[package]]\nname = "octos-cli"\nversion = "2.0.3"\nsource = "git+https://github.com/octos-org/octos.git?rev={rev}#{rev}"\n')
            self.assertEqual(build.octos_revision(lock), rev)
            lock.write_text("[[package]]\nname = \"serde\"\n")
            with self.assertRaises(RuntimeError):
                build.octos_revision(lock)


    def test_rustflags_remap_the_checkout_and_cargo_home(self):
        flags = build.rustflags({"RUSTFLAGS": "-C debuginfo=0", "CARGO_HOME": "/opt/cargo"})
        self.assertTrue(flags.startswith("-C debuginfo=0 "))
        self.assertIn("--remap-path-prefix=/opt/cargo=/cargo", flags)
        # rustc applies the last matching remap: the checkout wins over home.
        self.assertTrue(flags.endswith(f"--remap-path-prefix={build.REPO}=/octosense"))

    def test_personal_paths_scan_only_native_libraries(self):
        import zipfile
        users = b"/Users" + b"/"  # split so the tracked-path guard does not flag the fixture
        with tempfile.TemporaryDirectory() as temp:
            apk = Path(temp) / "home.apk"
            with zipfile.ZipFile(apk, "w") as archive:
                archive.writestr("lib/arm64-v8a/libclean.so", b"/cargo/registry/src/x.rs\0/octosense/phone")
                archive.writestr("lib/arm64-v8a/libleak.so", b"\0" + users + b"Shared/build/cargo/git/x.rs\0")
                archive.writestr("assets/readme.txt", users + b"someone")
            self.assertEqual(build.personal_paths(apk, home="/nonexistent-home"),
                             {"lib/arm64-v8a/libleak.so": [users.decode()]})


class StagingTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        self.receipt = {"schema_version": 1, "variant": "rom", "development": False, "artifacts": {}}
        for name in ("OctoSenseHome.apk", "OctoSenseBridge.apk"):
            data = name.encode()
            (self.directory / name).write_bytes(data)
            self.receipt["artifacts"][name] = {"sha256": hashlib.sha256(data).hexdigest(), "certificate_sha256": "abc"}

    def write_receipt(self):
        (self.directory / "build.json").write_text(json.dumps(self.receipt))

    def test_accepts_the_recorded_pair(self):
        self.write_receipt()
        self.assertEqual(stage.verify(self.directory), self.receipt)

    def test_rejects_standalone_on_the_rom_channel(self):
        self.receipt["variant"] = "standalone"
        self.write_receipt()
        with self.assertRaises(ValueError):
            stage.verify(self.directory)

    def test_rom_channel_rejects_developer_options_even_with_platform_signing(self):
        self.receipt["dev_mode"] = True
        self.write_receipt()
        with self.assertRaisesRegex(ValueError, "developer mode"):
            stage.verify(self.directory)

    def test_rom_channel_rejects_a_home_test_identity(self):
        self.receipt["home_package"] = "dev.makepad.octosense.studio"
        self.write_receipt()
        with self.assertRaisesRegex(ValueError, "test package"):
            stage.verify(self.directory)

    def test_rejects_an_apk_replaced_after_signing(self):
        self.write_receipt()
        (self.directory / "OctoSenseHome.apk").write_bytes(b"another APK")
        with self.assertRaises(ValueError):
            stage.verify(self.directory)

    def test_rejects_different_home_bridge_signers(self):
        self.receipt["artifacts"]["OctoSenseBridge.apk"]["certificate_sha256"] = "def"
        self.write_receipt()
        with self.assertRaises(ValueError):
            stage.verify(self.directory)


class NativeLibraryStagingTests(unittest.TestCase):
    """Home is staged without its lib/ entries: its libraries (the octos
    kernel among them) are installed as files in the app's lib/arm64 dir."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        self.apk = self.directory / "built.apk"
        self.out = self.directory / "prebuilt"
        self.out.mkdir()

    def write_apk(self, libraries):
        with zipfile.ZipFile(self.apk, "w") as archive:
            archive.writestr("AndroidManifest.xml", b"manifest")
            archive.writestr(zipfile.ZipInfo("resources.arsc"), b"table")
            archive.writestr("classes.dex", b"dex", compress_type=zipfile.ZIP_DEFLATED)
            for name, data in libraries.items():
                archive.writestr(name, data, compress_type=zipfile.ZIP_DEFLATED)

    def test_libraries_leave_the_apk_for_the_lib_dir(self):
        self.write_apk({"lib/arm64-v8a/libmakepad.so": b"home", "lib/arm64-v8a/liboctos.so": b"kernel"})
        stale = self.out / "lib/arm64/libold.so"
        stale.parent.mkdir(parents=True)
        stale.write_bytes(b"old")
        self.assertEqual(stage.split_native_libraries(self.apk, self.out), ["libmakepad.so", "liboctos.so"])
        self.assertEqual((self.out / "lib/arm64/libmakepad.so").read_bytes(), b"home")
        self.assertEqual((self.out / "lib/arm64/liboctos.so").read_bytes(), b"kernel")
        self.assertFalse(stale.exists())
        with zipfile.ZipFile(self.out / "OctoSenseHome.apk") as staged:
            self.assertEqual(staged.namelist(), ["AndroidManifest.xml", "resources.arsc", "classes.dex"])
            self.assertEqual(staged.getinfo("resources.arsc").compress_type, zipfile.ZIP_STORED)
            self.assertEqual(staged.read("classes.dex"), b"dex")

    def test_a_home_without_its_kernel_is_refused(self):
        self.write_apk({"lib/arm64-v8a/libmakepad.so": b"home"})
        with self.assertRaises(ValueError):
            stage.split_native_libraries(self.apk, self.out)
        self.assertFalse((self.out / "OctoSenseHome.apk").exists())

    def test_other_abis_are_refused(self):
        self.write_apk({"lib/arm64-v8a/libmakepad.so": b"home", "lib/arm64-v8a/liboctos.so": b"kernel",
                        "lib/x86_64/libmakepad.so": b"x86"})
        with self.assertRaises(ValueError):
            stage.split_native_libraries(self.apk, self.out)


class VendorLayerTests(unittest.TestCase):
    """The product layer installs what stage-home.py stages, and the kernel
    can run under SELinux enforcing."""

    vendor = ROOT / "vendor/octosense"

    def test_android_mk_installs_each_staged_library_into_homes_lib_dir(self):
        mk = (self.vendor / "Android.mk").read_text()
        self.assertIn("LOCAL_MODULE := OctoSenseHome\n", mk)
        for line in ("LOCAL_MODULE_CLASS := APPS", "LOCAL_SRC_FILES := prebuilt/OctoSenseHome.apk",
                     "LOCAL_CERTIFICATE := platform", "LOCAL_PRIVILEGED_MODULE := true",
                     "LOCAL_SYSTEM_EXT_MODULE := true", "include $(BUILD_PREBUILT)"):
            self.assertIn(line + "\n", mk)
        libraries = re.search(r"LOCAL_PREBUILT_JNI_LIBS := \\\n((?:\s+\S+(?: \\)?\n)+)", mk).group(1).split()
        self.assertEqual([lib for lib in libraries if lib != "\\"],
                         [f"prebuilt/{stage.STAGED_LIB_DIR}/{name}" for name in stage.HOME_LIBRARIES])
        # One definition only: Android.bp keeps the other imports.
        self.assertNotIn('name: "OctoSenseHome"', (self.vendor / "Android.bp").read_text())

    def test_the_kernel_is_executable_on_the_image(self):
        config = configparser.ConfigParser()
        config.read(self.vendor / "config.fs")
        entry = config["system_ext/priv-app/OctoSenseHome/lib/arm64/liboctos.so"]
        self.assertEqual(entry["mode"], "0755")
        self.assertIn("TARGET_FS_CONFIG_GEN += vendor/octosense/config.fs",
                      (self.vendor / "BoardConfigOctoSense.mk").read_text())

    def test_the_kernel_may_serve_its_goal_socket(self):
        policy = (self.vendor / "sepolicy/private/octosense_kernel.te").read_text()
        self.assertIn("allow platform_app app_data_file:sock_file { create getattr setattr unlink write };", policy)
        # Nothing else is granted: the other kernel denials are benign probes.
        rules = [line for line in policy.splitlines() if line and not line.startswith("#")]
        self.assertEqual([rule for rule in rules if rule.startswith("allow")],
                         ["allow platform_app app_data_file:sock_file { create getattr setattr unlink write };"])
        self.assertTrue(all(rule.startswith(("allow ", "dontaudit ")) for rule in rules))


if __name__ == "__main__":
    unittest.main()
