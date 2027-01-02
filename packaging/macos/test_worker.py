"""Exercise the signed child, its readiness boundary and fail-closed paths."""
import plistlib
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def run_worker(server, success):
    result = subprocess.run(
        [server, "--supervised-plugin", "--subject-worker"],
        cwd="/", env={}, input=b'"Synthetic"', capture_output=True, timeout=5,
    )
    if success:
        if result.returncode or result.stdout != b"Rallow":
            raise RuntimeError(f"Confined worker failed: {result!r}")
    elif result.returncode == 0 or result.stdout:
        raise RuntimeError("Invalid worker accepted data or emitted readiness")


def verify(server):
    app = server.parent / "PlunderWorker.app"
    binary = app / "Contents/MacOS/PlunderWorker"
    subprocess.run(["codesign", "--verify", "--strict", app], check=True)
    signed = subprocess.check_output(["codesign", "-d", "--xml", "--entitlements", "-", binary])
    if plistlib.loads(signed) != {"com.apple.security.app-sandbox": True}:
        raise RuntimeError("Unexpected sandbox entitlements")
    run_worker(server, True)
    with tempfile.TemporaryDirectory() as root:
        copy = Path(root) / "plunderd"
        shutil.copy2(server, copy)
        run_worker(copy, False)
        helper = Path(root) / app.name
        shutil.copytree(app, helper)
        subprocess.run(["codesign", "--force", "--sign", "-", helper], check=True)
        run_worker(copy, False)
        # The normal supervisor must hold the send even with a runnable helper.
        result = subprocess.run([copy, "--check-send-guards"], timeout=8, capture_output=True)
        if result.returncode == 0:
            raise RuntimeError("Send guards accepted an unconfined worker")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
