"""Preserve complete upstream notices from locked Cargo and resolved Android packages.

Run after collect-licenses.ps1 and collect-android-licenses.ps1. --check compares
the generated documents with committed assets without writing anything.
Only local package caches are read; no network or credentials are used.
"""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import tomllib
import zipfile
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "app/src/main/assets/licenses"
NOTICE = re.compile(r"^(?:licen[cs]e|copying|copyright|notice|third.party.licenses?)(?:[-._].*)?$", re.I)


def read_text(data):
    # Upstream files are UTF-8; reject invalid data instead of losing attribution.
    text = data.decode("utf-8-sig").replace("\r\n", "\n").replace("\r", "\n")
    if "\ufffd" in text:
        # Some Google AARs already contain U+FFFD in template punctuation.
        # Preserve that fact explicitly instead of guessing the missing glyph.
        text = "[Literal upstream U+FFFD characters are written as \\uFFFD below.]\n" + text.replace("\ufffd", r"\uFFFD")
    return text


def archive_notices(data, prefix=""):
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for name in sorted(archive.namelist()):
            if name.endswith("/"):
                continue
            content = archive.read(name)
            if NOTICE.match(Path(name).name):
                yield prefix + name, read_text(content)
            elif name.endswith(".jar"):
                yield from archive_notices(content, prefix + name + "!/")


def generate():
    registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/src"
    modules = Path(os.environ.get("GRADLE_USER_HOME", Path.home() / ".gradle")) / "caches/modules-2/files-2.1"
    groups = {"rust": [], "android": []}
    lock = tomllib.loads((ROOT / "rust/Cargo.lock").read_text(encoding="utf-8"))
    for crate in sorted(lock["package"], key=lambda c: (c["name"], c["version"])):
        if not crate.get("source"):
            continue
        name, version = crate["name"], crate["version"]
        matches = sorted(registry.glob(f"*/{name}-{version}"))
        if not matches:
            raise RuntimeError(f"Missing cached source: {name}@{version}")
        source = matches[0]
        metadata = tomllib.loads((source / "Cargo.toml").read_text(encoding="utf-8"))["package"]
        documents = [(p.relative_to(source).as_posix(), read_text(p.read_bytes()))
                     for p in sorted(source.rglob("*")) if p.is_file() and NOTICE.match(p.name)]
        license_file = metadata.get("license-file")
        if license_file and all(path != license_file for path, _ in documents):
            documents.append((license_file, read_text((source / license_file).read_bytes())))
        info = (f"Declared license: {metadata.get('license', '')}\n"
                f"Published source: https://crates.io/api/v1/crates/{name}/{version}/download\n"
                f"Repository: {metadata.get('repository', metadata.get('homepage', ''))}\n")
        if not documents:
            info += "The published crate contains no separate license file; see the declared license texts in this app.\n"
        if name.startswith("symphonia"):
            info += "MPL-covered sources: use the exact published-source archive above. No modifications to these library sources are made by TJA Pocket.\n"
        groups["rust"].append((f"rust:{name}@{version}", info, documents))

    for line in (ASSETS / "android-libraries.tsv").read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        module, version, license_name = line.split("\t")[:3]
        group, name = module.split(":")
        source = modules / group / name / version
        archives = sorted(p for p in source.glob("*/*") if p.suffix in (".aar", ".jar"))
        if not archives:
            metadata = [json.loads(p.read_text(encoding="utf-8")) for p in source.glob("*/*.module")]
            redirects = [v["available-at"] for m in metadata for v in m.get("variants", []) if "available-at" in v]
            pom_only = any(ET.parse(p).findtext("{*}packaging") == "pom" for p in source.glob("*/*.pom"))
            if not redirects and not pom_only:
                raise RuntimeError(f"Missing cached Android archive: {module}@{version}")
        documents = []
        for archive in archives:
            documents.extend(archive_notices(archive.read_bytes(), archive.name + "!/"))
        poms = sorted(source.glob("*/*.pom"))
        if not poms:
            raise RuntimeError(f"Missing POM: {module}@{version}")
        # Preserve the upstream declaration as well as every embedded notice.
        documents.extend((p.name, read_text(p.read_bytes())) for p in poms)
        groups["android"].append((f"android:{module}@{version}", f"Recorded license: {license_name}\n", documents))

    outputs, index = {}, []
    for ecosystem, components in groups.items():
        relative = f"licenses/{ecosystem}-notices.txt"
        text = f"Complete upstream notices — {ecosystem}\n\n"
        for component, info, documents in components:
            block = info + "\n" + "\n\n".join(f"--- {path} ---\n{body}" for path, body in documents) + "\n"
            text += f"===== {component} =====\n"
            start = len(text.encode())
            text += block
            index.append("\t".join((component, relative, str(start), str(len(block.encode())), hashlib.sha256(block.encode()).hexdigest())))
            text += "\n"
        outputs[ASSETS / f"{ecosystem}-notices.txt"] = text
    outputs[ASSETS / "notice-index.tsv"] = "\n".join(index) + "\n"
    return outputs


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    generated = generate()
    for path, text in generated.items():
        if "\ufffd" in text:
            raise RuntimeError(f"Invalid replacement character in {path}")
        if args.check:
            if not path.is_file() or path.read_text(encoding="utf-8") != text:
                raise SystemExit(f"Outdated upstream notices: {path}")
        else:
            path.write_text(text, encoding="utf-8", newline="\n")
        print(f"{'checked' if args.check else 'wrote'} {path.name}: {len(text.encode())} bytes")
