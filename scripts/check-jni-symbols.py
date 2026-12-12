"""Fail when a Kotlin `external fun` has no JNI symbol in a built .so.

Compares the Java_* dynamic symbols of each given libtja_app.so (read with
llvm-nm -D) against the JNI names derived from every `external fun` under
app/src/main/java. A name the Kotlin side declares but a .so does not export
would crash at runtime with UnsatisfiedLinkError, so it fails the check.

Usage: python scripts/check-jni-symbols.py <ndk_bin_dir> <libtja_app.so> [...]
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KOTLIN_DIR = ROOT / "app" / "src" / "main" / "java"


def jni_escape(name: str) -> str:
    out = []
    for ch in name:
        if ch == "_":
            out.append("_1")
        elif ch == ";":
            out.append("_2")
        elif ch == "[":
            out.append("_3")
        elif ch == "/":
            out.append("_")
        elif ch == ".":
            out.append("_")
        elif ord(ch) < 128:
            out.append(ch)
        else:
            out.append("_0%04x" % ord(ch))
    return "".join(out)


def strip_comments_and_strings(text: str) -> str:
    text = re.sub(r"//[^\n]*", "", text)
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r'"""(?:.|\n)*?"""', '""""""', text)
    text = re.sub(r'"(?:\\.|[^"\\\n])*"', '""', text)
    text = re.sub(r"'(?:\\.|[^'\\\n])'", "''", text)
    return text


def kotlin_jni_names() -> list[str]:
    names: list[str] = []
    type_decl = re.compile(r"\b(object|class)\s+(\w+)")
    companion = re.compile(r"\bcompanion\s+object\b")
    external = re.compile(r"\bexternal\s+fun\s+(\w+)")
    for path in sorted(KOTLIN_DIR.rglob("*.kt")):
        text = strip_comments_and_strings(path.read_text(encoding="utf-8"))
        pkg_m = re.search(r"^\s*package\s+([\w.]+)", text, re.M)
        package = pkg_m.group(1) if pkg_m else ""
        # enclosing type stack: (declared name, brace depth of its body - 1)
        stack: list[tuple[str, int]] = []
        pending: list[str] = []
        depth = 0
        pos = 0
        tokens = re.finditer(
            r"\b(object|class)\s+(\w+)|\bcompanion\s+object\b|\bexternal\s+fun\s+(\w+)|[{}]",
            text,
        )
        file_class = path.stem[:1].upper() + path.stem[1:] + "Kt"
        for tok in tokens:
            word = tok.group(0)
            if word == "{":
                depth += 1
                if pending:
                    stack.append((pending.pop(), depth - 1))
            elif word == "}":
                while stack and stack[-1][1] >= depth:
                    stack.pop()
                depth -= 1
            elif tok.group(1) == "object" or tok.group(1) == "class":
                pending.append(tok.group(2))
            elif word.startswith("companion"):
                outer = stack[-1][0] if stack else file_class
                pending.append(outer + "$Companion")
            elif tok.group(3):
                owner = stack[-1][0] if stack else file_class
                full = f"{package}.{owner}" if package else owner
                names.append("Java_" + jni_escape(full) + "_" + jni_escape(tok.group(3)))
            pos = tok.end()
    return names


def so_jni_names(nm: str, so: Path) -> set[str]:
    out = subprocess.run(
        [nm, "-D", "--defined-only", str(so)],
        capture_output=True, text=True,
    )
    if out.returncode != 0:
        # llvm-nm may not support --defined-only on every NDK version.
        out = subprocess.run([nm, "-D", str(so)], capture_output=True, text=True)
    if out.returncode != 0:
        print(f"error: {nm} failed on {so}:\n{out.stderr}", file=sys.stderr)
        sys.exit(2)
    return set(re.findall(r"\bJava_[A-Za-z0-9_]+", out.stdout))


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    ndk_bin = Path(argv[1])
    nm = ndk_bin / "llvm-nm.exe"
    if not nm.is_file():
        nm = ndk_bin / "llvm-nm"
    expected = kotlin_jni_names()
    dupes = sorted({n for n in expected if expected.count(n) > 1})
    if dupes:
        print("error: overloaded external fun (needs long JNI names): "
              + ", ".join(dupes), file=sys.stderr)
        return 1
    wanted = set(expected)
    failed = False
    for so_arg in argv[2:]:
        so = Path(so_arg)
        have = so_jni_names(str(nm), so)
        missing = sorted(wanted - have)
        print(f"{so}: {len(wanted & have)}/{len(wanted)} JNI symbols present")
        if missing:
            failed = True
            for name in missing:
                print(f"  missing: {name}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
