"""Build the Tauri update feed from the signed release assets."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

assets = {
    "darwin-aarch64": "ptyra-macos-arm64.app.tar.gz",
    "darwin-x86_64": "ptyra-macos-x86_64.app.tar.gz",
    "linux-x86_64": "ptyra-linux-x86_64.AppImage",
    "linux-aarch64": "ptyra-linux-aarch64.AppImage",
    "windows-x86_64": "ptyra-windows-x86_64.msi",
}


def manifest(directory, tag):
    base = "https://github.com/Ptyra/ptyra/releases"
    platforms = {}
    for target, name in assets.items():
        if not (directory / name).is_file():
            raise FileNotFoundError(name)
        signature = (directory / (name + ".sig")).read_text().strip()
        if not signature:
            raise ValueError(f"Empty signature for {name}")
        platforms[target] = {"url": f"{base}/download/{tag}/{name}", "signature": signature}
    return {
        "version": tag.removeprefix("v"),
        "pub_date": datetime.now(timezone.utc).isoformat(),
        "notes": f"{base}/tag/{tag}",
        "platforms": platforms,
    }


def test():
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        for name in assets.values():
            (directory / name).touch()
            (directory / (name + ".sig")).write_text(name + "\n")
        feed = manifest(directory, "v1.2.3")
        assert feed["version"] == "1.2.3" and len(feed["platforms"]) == 5
        mac = feed["platforms"]["darwin-aarch64"]
        assert mac["url"].endswith("/download/v1.2.3/ptyra-macos-arm64.app.tar.gz")
        assert mac["signature"] == "ptyra-macos-arm64.app.tar.gz"
        (directory / "ptyra-windows-x86_64.msi.sig").unlink()
        try:
            manifest(directory, "v1.2.3")
        except FileNotFoundError:
            return
        raise AssertionError("Accepted an unsigned package")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        test()
    else:
        release = Path("release")
        feed = manifest(release, os.environ["GITHUB_REF_NAME"])
        (release / "latest.json").write_text(json.dumps(feed, indent=2) + "\n")
