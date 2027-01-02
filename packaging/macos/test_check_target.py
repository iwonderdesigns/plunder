"""Synthetic otool output lets Linux test the macOS packaging guard."""
import tempfile
import unittest
from pathlib import Path

from check_target import check, check_toolchain, deployment_target, version


def commands(target):
    return f"""Load command 10
      cmd LC_BUILD_VERSION
  cmdsize 32
 platform 1
    minos {target}
      sdk 27.0
Load command 11
      cmd LC_SOURCE_VERSION
  version 1.0
"""


class Compatibility(unittest.TestCase):
    def test_deployment_target_not_sdk(self):
        self.assertEqual(deployment_target(commands("26.0")), "26.0")
        self.assertEqual(deployment_target("cmd LC_VERSION_MIN_MACOSX\n version 12.0\n sdk 26"), "12.0")
        self.assertEqual(version("26"), version("26.0.0"))
        self.assertGreater(version("26.10"), version("26.9"))
        self.assertGreater(version("26.0.1"), version("26"))

    def test_missing_and_foreign_targets(self):
        for output in ("", "cmd LC_UUID", commands("17").replace("platform 1", "platform 2")):
            with self.assertRaises(ValueError):
                deployment_target(output)

    def test_application_sdk_and_deployment_target(self):
        major = int(Path(__file__).with_name("current-major").read_text())
        minimum = f"{major - 1}.0"
        current = commands(minimum).replace("sdk 27.0", f"sdk {major}.0")
        check_toolchain(Path("app"), minimum, lambda path: current)
        with self.assertRaisesRegex(ValueError, "PlunderWorker.*SDK"):
            check_toolchain(Path("app"), minimum, lambda path:
                            current.replace(f"sdk {major}.0", f"sdk {minimum}")
                            if path.name == "PlunderWorker" else current)
        with self.assertRaisesRegex(ValueError, "previous major"):
            check_toolchain(Path("app"), str(major), lambda path: current)

    def test_nested_glib(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(tmp) / "Plunder.app"
            lib = app / "Contents" / "Frameworks" / "libglib-2.0.0.dylib"
            lib.parent.mkdir(parents=True)
            (lib.parent / "notice").write_text("license")
            with self.assertRaisesRegex(ValueError, "No Mach-O"):
                check(app, "26.0")
            lib.write_bytes(bytes.fromhex("cffaedfe"))
            (lib.parent / "helper").write_bytes(bytes.fromhex("cafebabe"))
            (lib.parent / "link").symlink_to(lib)
            self.assertEqual(check(app, "26.0", lambda path: commands("26.0")), 2)
            with self.assertRaisesRegex(ValueError, "libglib.*requires macOS 27.0"):
                check(app, "26.0", lambda path: commands("27.0" if path == lib else "14.0"))


if __name__ == "__main__":
    unittest.main()
