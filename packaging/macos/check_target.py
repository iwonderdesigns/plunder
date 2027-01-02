"""Check the arm64 deployment target of every Mach-O before release signing."""
import re
import subprocess
import sys
from pathlib import Path

# Thin and universal Mach-O headers in either byte order.
MAGIC = {bytes.fromhex(x) for x in ("feedface", "feedfacf", "cafebabe", "cafebabf")}
MAGIC |= {value[::-1] for value in MAGIC}


def version(value):
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", value):
        raise ValueError(f"invalid deployment target {value!r}")
    return tuple(map(int, value.split("."))) + (0,) * (2 - value.count("."))


def deployment_target(commands):
    # The SDK version can be newer than the OS. Only the minimum matters.
    for block in re.split(r"(?m)^Load command \d+\s*$", commands):
        fields = dict(re.findall(r"(?m)^\s*(cmd|platform|minos|version)\s+(\S+)", block))
        if fields.get("cmd") == "LC_BUILD_VERSION":
            if fields.get("platform", "").lower() not in ("1", "macos", "macosx"):
                raise ValueError("expected a macOS binary")
            return fields.get("minos", "")
        if fields.get("cmd") == "LC_VERSION_MIN_MACOSX":
            return fields.get("version", "")
    raise ValueError("missing arm64 macOS deployment target")


def inspect(path):
    return subprocess.check_output(["otool", "-arch", "arm64", "-l", str(path)], text=True)


def check_toolchain(app, minimum, read_commands=inspect):
    current = int(Path(__file__).with_name("current-major").read_text().strip())
    if version(minimum) != (current - 1, 0, 0):
        raise ValueError("Release minimum must be the previous major macOS version")
    for name in ("MacOS/plunder-desktop", "MacOS/plunder", "MacOS/plunderd",
                 "Helpers/PlunderWorker.app/Contents/MacOS/PlunderWorker"):
        path = app / "Contents" / name
        commands = read_commands(path)
        sdk = re.search(r"(?m)^\s*sdk\s+(\S+)", commands)
        if not sdk or version(sdk[1])[0] != current:
            raise ValueError(f"{path} must be built with macOS SDK {current}")
        if version(deployment_target(commands)) != version(minimum):
            raise ValueError(f"{path} must target macOS {minimum}")


def check(app, minimum, read_commands=inspect):
    limit = version(minimum)
    checked = 0
    problems = []
    for path in (app / "Contents").rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        with path.open("rb") as binary:
            if binary.read(4) not in MAGIC:
                continue
        checked += 1
        try:
            target = deployment_target(read_commands(path))
            if version(target) > limit:
                problems.append(f"{path} requires macOS {target}, release supports {minimum}")
        except (ValueError, subprocess.CalledProcessError) as error:
            problems.append(f"{path} cannot verify arm64 compatibility ({error})")
    if not checked:
        raise ValueError(f"No Mach-O binaries found in {app}")
    if problems:
        raise ValueError("\n".join(problems))
    return checked


if __name__ == "__main__":
    try:
        check_toolchain(Path(sys.argv[1]), sys.argv[2])
        print(f"Checked {check(Path(sys.argv[1]), sys.argv[2])} bundled Mach-O binaries")
    except ValueError as error:
        sys.exit(str(error))
