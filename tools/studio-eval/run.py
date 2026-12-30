#!/usr/bin/env python3
"""Run the local headless App Studio evaluation suite.

Executes the canonical offline Splash app corpus (and an optional generated
bundle directory) against real offline bundle admission/lints, Splash VM
validation, headless Cx::new layout checks, scripted touch/text interactions,
runtime handler error capture, storage read back by a second run, corrupt-JSON
fault injection, and contrast calibration.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def main() -> int:
    parser = argparse.ArgumentParser(description="Run headless App Studio evaluation suite.")
    parser.add_argument(
        "--bundle-dir",
        type=Path,
        default=None,
        help="Optional extra Studio bundle directory (manifest.json + main.splash + optional eval.json) to evaluate.",
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Optional path to write a JSON report of all evaluated cases.",
    )
    parser.add_argument(
        "--cargo-target-dir",
        type=Path,
        default=None,
        help="Optional CARGO_TARGET_DIR to reuse an existing compiled cache.",
    )
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parents[2]
    phone_dir = repo_root / "phone"

    with tempfile.TemporaryDirectory(prefix="octosense-studio-eval-") as tmp:
        tmp_path = Path(tmp)
        home_dir = tmp_path / "home"
        rinx_dir = tmp_path / "rinx"
        home_dir.mkdir()
        rinx_dir.mkdir()

        json_out = args.json_out.resolve() if args.json_out else (tmp_path / "report.json")
        env = os.environ.copy()
        env["OCTOSENSE_HOME"] = str(home_dir)
        env["RINX_DATA_DIR"] = str(rinx_dir)
        env["MAKEPAD_HIDE_WINDOWS"] = "1"
        env["STUDIO_EVAL_JSON_OUT"] = str(json_out)
        if args.bundle_dir is not None:
            env["STUDIO_EVAL_BUNDLE_DIR"] = str(args.bundle_dir.resolve())
        if args.cargo_target_dir is not None:
            env["CARGO_TARGET_DIR"] = str(args.cargo_target_dir.resolve())

        cmd = [
            "cargo",
            "test",
            "--locked",
            "--features",
            "mobile-apps,dev-mode",
            "-p",
            "octosense-shell",
            "--",
            "studio::apps::eval_suite",
            "--nocapture",
        ]
        result = subprocess.run(cmd, cwd=phone_dir, env=env)
        if json_out.is_file():
            data = json.loads(json_out.read_text(encoding="utf-8"))
            cases = data.get("cases", [])
            passed = sum(1 for c in cases if c.get("passed"))
            print(f"\nStudio eval summary: {passed}/{len(cases)} cases passed.")
            for c in cases:
                status = "PASS" if c.get("passed") else "FAIL"
                print(
                    f"  [{status}] {c['name']}: id={c.get('bundle_id') or '-'} "
                    f"steps={c.get('steps_run', 0)} reload={'yes' if c.get('reload_checked') else 'no'} "
                    f"faults={c.get('storage_faults_checked', 0)} "
                    f"findings={c.get('finding_count', 0)}"
                )
                if c.get("failure"):
                    print(f"         failure: {c['failure']}")
        return result.returncode


if __name__ == "__main__":
    sys.exit(main())
