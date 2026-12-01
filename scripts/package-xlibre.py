#!/usr/bin/env python3
"""Package an audited, installed XLibre build without host state or vendor code."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile

VERSION = "25.1.11"
PREFIX = Path("/opt/aurora-xlibre") / VERSION
NAME = f"aurora-xlibre-{VERSION}-linux-x86_64-v3-glibc2.42"
SOURCES = {
    "xserver": {
        "repository": "https://github.com/X11Libre/xserver",
        "tag": "xlibre-xserver-25.1.11",
        "commit": "ec1f2d37daa1450d8452abb547de4546321d7bb9",
    },
    "xf86-input-libinput": {
        "repository": "https://github.com/X11Libre/xf86-input-libinput",
        "tag": "xlibre-xf86-input-libinput-25.0.1",
        "commit": "4eb6691efeef4969a05b1d6b77d980943fb9760e",
    },
}


def command(*argv):
    return subprocess.run(argv, check=True, capture_output=True, text=True).stdout.strip()


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def copy_tree(source, target):
    """Only copy files beneath the approved runtime/SDK trees."""
    for path in sorted(source.rglob("*")):
        relative = path.relative_to(source)
        destination = target / relative
        if path.name == "nvidia_drv.so":
            continue
        if path.is_symlink():
            if relative != Path("X") or os.readlink(path) != "Xorg":
                raise RuntimeError(f"Unexpected build-tree symlink: {relative}")
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.symlink_to("Xorg")
        elif path.is_dir():
            destination.mkdir(parents=True, exist_ok=True)
        elif path.is_file():
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources", required=True, type=Path,
                        help="directory containing clean xserver and xf86-input-libinput checkouts")
    parser.add_argument("--server-build", required=True, type=Path)
    parser.add_argument("--input-build", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[1]
    args.output.mkdir(parents=True, exist_ok=True)
    root = args.output / NAME
    if root.exists():
        raise SystemExit(f"Staging directory already exists: {root}")
    for component, pin in SOURCES.items():
        source = args.sources / component
        if command("git", "-C", str(source), "rev-parse", "HEAD") != pin["commit"]:
            raise SystemExit(f"Wrong source revision: {component}")
        if command("git", "-C", str(source), "status", "--porcelain"):
            raise SystemExit(f"Source checkout is modified: {component}")
    root.mkdir()
    payload = root / "prefix"
    # No etc/, var/, caches, authentication files or host symlink targets.
    for part in ("bin", "include", "lib/pkgconfig", "lib/xorg/modules",
                 "share/X11/xorg.conf.d", "share/aclocal", "share/man"):
        copy_tree(PREFIX / part, payload / part)
    (payload / "lib/xorg").mkdir(parents=True, exist_ok=True)
    shutil.copy2(PREFIX / "lib/xorg/protocol.txt", payload / "lib/xorg/protocol.txt")
    for source, destination in (
        ("scripts/install-xlibre-bundle.sh", "install.sh"),
        ("scripts/startxaurora", "startxaurora"),
        ("scripts/aurora-xinitrc", "aurora-xinitrc"),
        ("docs/xlibre.md", "README.md"),
    ):
        shutil.copy2(repo / source, root / destination)
    licenses = root / "licenses"
    licenses.mkdir()
    for component in SOURCES:
        shutil.copy2(args.sources / component / "COPYING", licenses / f"{component}-COPYING")
    if (repo / "LICENSE").exists():
        shutil.copy2(repo / "LICENSE", licenses / "Aurora-LICENSE")
    build_options = {}
    for component, build in (("xserver", args.server_build),
                             ("xf86-input-libinput", args.input_build)):
        options = json.loads((build / "meson-info/intro-buildoptions.json").read_text())
        build_options[component] = {
            option["name"]: option["value"] for option in options
            if option["section"] in ("user", "compiler") or option["name"] in
            ("prefix", "libdir", "buildtype", "b_ndebug", "b_lto", "warning_level")
        }
        if build_options[component]["prefix"] != str(PREFIX):
            raise SystemExit(f"Wrong compiled prefix in {component}")
    inventory = []
    libraries = {}
    all_glibc = set()
    for path in sorted(payload.rglob("*")):
        if not path.is_file() or path.is_symlink() or path.read_bytes()[:4] != b"\x7fELF":
            continue
        versions = command("readelf", "--version-info", str(path))
        glibc = set(re.findall(r"GLIBC_[0-9.]+", versions))
        all_glibc.update(glibc)
        notes = command("readelf", "-n", str(path))
        dynamic = command("readelf", "-d", str(path))
        needed = sorted(set(re.findall(r"Shared library: \[(.*?)\]", dynamic)))
        inventory.append({
            "file": str(path.relative_to(root)),
            "sha256": sha256(path),
            "needed": needed,
            "glibc_symbols": sorted(glibc),
            "isa": [line.strip() for line in notes.splitlines()
                    if "ISA needed:" in line],
        })
        result = command("ldd", str(path))
        if "not found" in result:
            raise SystemExit(f"Unresolved shared library in {path.name}")
        for line in result.splitlines():
            match = re.match(r"\s*(\S+)\s+=>\s+(/\S+)", line)
            if match:
                libraries[match[1]] = match[2]
    maximum = max(all_glibc, key=lambda v: tuple(map(int, v.split("_")[1].split("."))))
    if maximum != "GLIBC_2.42":
        raise SystemExit(f"Review asset/installer ABI naming before packaging: {maximum}")
    xorg = next(item for item in inventory if item["file"] == "prefix/bin/Xorg")
    if not any("x86-64-v3" in line for line in xorg["isa"]):
        raise SystemExit("Review asset CPU naming before packaging this different build.")
    runtime_lines = ["# Runtime libraries resolved on the build host; versions are observations, not minimums.",
                     "# SONAME\tresolved path\towning package"]
    for soname, path in sorted(libraries.items()):
        owner = subprocess.run(["pacman", "-Q", "-o", path],
                               capture_output=True, text=True).stdout.strip()
        runtime_lines.append(f"{soname}\t{path}\t{owner or 'unavailable'}")
    (root / "runtime-libraries.tsv").write_text("\n".join(runtime_lines) + "\n")
    manifest = {
        "name": NAME,
        "version": VERSION,
        "compiled_prefix": str(PREFIX),
        "architecture": "x86_64-v3",
        "minimum_glibc": "2.42",
        "elf_kernel_abi": "Linux 6.1.0",
        "nvidia_outputclass_kernel_requirement": "Linux >= 6.12 with CONFIG_DRM; distro NVIDIA driver required",
        "sources": SOURCES,
        "aurora_packaging_commit": command("git", "-C", str(repo), "rev-parse", "HEAD"),
        "compiler": command("cc", "--version").splitlines()[0],
        "build_options": build_options,
        "elf_inventory": inventory,
        "not_bundled": ["proprietary NVIDIA libraries", "distro runtime shared libraries",
                        "host Xorg configuration", "host logs", "Xauthority",
                        "desktop sessions", "VPN configuration"],
    }
    (root / "manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    checksums = []
    for path in sorted(root.rglob("*")):
        if path.is_file():
            checksums.append(f"{sha256(path)}  {path.relative_to(root)}")
    (root / "SHA256SUMS").write_text("\n".join(checksums) + "\n")
    epoch = int(command("git", "-C", str(args.sources / "xserver"), "show",
                        "-s", "--format=%ct", SOURCES["xserver"]["commit"]))

    def normalize(info):
        info.uid = info.gid = 0
        info.uname = info.gname = "root"
        info.mtime = epoch
        return info

    archive = args.output / f"{NAME}.tar.gz"
    with archive.open("wb") as raw:
        with gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=epoch) as compressed:
            with tarfile.open(fileobj=compressed, mode="w|", format=tarfile.PAX_FORMAT) as tar:
                tar.add(root, arcname=NAME, filter=normalize)
    digest = sha256(archive)
    (args.output / f"{NAME}.tar.gz.sha256").write_text(f"{digest}  {archive.name}\n")
    print(json.dumps({"archive": str(archive), "sha256": digest,
                      "bytes": archive.stat().st_size, "elf_files": len(inventory),
                      "runtime_libraries": len(libraries)}, sort_keys=True))


if __name__ == "__main__":
    main()
