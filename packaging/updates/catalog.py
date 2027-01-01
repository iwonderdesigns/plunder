"""Build the tap and release feeds from the final, stapled disk image."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
from xml.sax.saxutils import escape


def generate(dmg, version, minimum, output, signer, key):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("invalid release version")
    if minimum not in ("26", "26.0"):
        raise ValueError("update the Homebrew macOS requirement for this deployment target")
    channel = "preview" if version.startswith("0.") else "stable"
    url = "https://github.com/iwonderdesigns/plunder"
    download = f"{url}/releases/download/v{version}/Plunder-{version}-arm64.dmg"
    casks = output / "Casks"
    casks.mkdir(parents=True, exist_ok=True)
    manifest = dict(schemaVersion=1, channel=channel, version=version, minimumMacOS=minimum)
    (output / f"{channel}.json").write_text(json.dumps(manifest, indent=2) + "\n")
    with dmg.open("rb") as stream:
        digest = hashlib.sha256()
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    (casks / "plunder.rb").write_text(f'''cask "plunder" do
  version "{version}"
  sha256 "{digest.hexdigest()}"

  url "{url}/releases/download/v#{{version}}/Plunder-#{{version}}-arm64.dmg"
  name "Plunder"
  desc "Native email client"
  homepage "{url}"

  auto_updates true
  depends_on arch: :arm64
  depends_on macos: :tahoe

  app "Plunder.app"
  binary "#{{appdir}}/Plunder.app/Contents/MacOS/plunder"
end
''')
    sign = [signer, "--ed-key-file", key]
    signature = subprocess.check_output([*sign, "-p", dmg], text=True).strip()
    subprocess.run([*sign, "--verify", dmg, signature], check=True)
    feed = output / f"{channel}.xml"
    feed.write_text(f'''<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>Plunder {channel}</title>
    <sparkle:bundleIdentifier>com.iwonderdesigns.plunder.desktop</sparkle:bundleIdentifier>
    <item>
      <title>Plunder {version}</title>
      <link>{url}/releases/tag/v{version}</link>
      <sparkle:version>{version}</sparkle:version>
      <sparkle:minimumSystemVersion>{minimum}</sparkle:minimumSystemVersion>
      <enclosure url="{download}" length="{dmg.stat().st_size}" type="application/octet-stream" sparkle:edSignature="{escape(signature)}"/>
    </item>
  </channel>
</rss>
''')
    subprocess.run([*sign, feed], check=True)
    subprocess.run([*sign, "--verify", feed], check=True)


if __name__ == "__main__":
    dmg, version, minimum, output, signer, key = sys.argv[1:]
    generate(Path(dmg), version, minimum, Path(output), signer, key)
