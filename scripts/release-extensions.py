"""Build native archives and embed their verified URLs before packaging the app."""
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tarfile

root = Path(__file__).resolve().parents[1]
catalog = root / "extensions/catalog.json"
target = platform.system().lower().replace("darwin", "macos") + "-" + platform.machine().replace("arm64", "aarch64")
out = root / "release"
out.mkdir(exist_ok=True)
tag = os.environ["GITHUB_REF_NAME"]
entries = []
for entry in json.loads(catalog.read_text())["extensions"]:
    src = catalog.parent / entry["name"]
    manifest = json.loads((src / "extension.json").read_text())
    if target not in manifest["platforms"]:
        continue
    subprocess.run(["cargo", "build", "--locked", "--release"], cwd=src, check=True)
    binary = Path(manifest["run"][0]).name
    archive = out / f"{src.name}-{target}.tar.gz"
    with tarfile.open(archive, "w:gz") as package:
        package.add(src / "extension.json", "extension.json")
        package.add(src / "target/release" / binary, binary)
        if src.name == "browser":
            assert (root / "web/dist/index.html").is_file()
            package.add((root / "web/dist").resolve(), "ui")
    with tarfile.open(archive) as package:
        if not package.getmember(binary).mode & 0o111:
            raise SystemExit(f"{binary} is not executable")
        if src.name == "browser":
            package.getmember("ui/index.html")
    entry["platforms"] = {target: {
        "url": f"https://github.com/Ptyra/ptyra/releases/download/{tag}/{archive.name}",
        "sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
    }}
    entries.append(entry)
if not entries:
    raise SystemExit(f"No extensions for {target}")
catalog.write_text(json.dumps({"extensions": entries}, indent=2) + "\n")
