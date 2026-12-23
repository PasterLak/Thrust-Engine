import io
import re
import subprocess
import sys
import tokenize
from pathlib import Path

C_STYLE = {".rs", ".slang", ".hlsl", ".glsl", ".c", ".h", ".cpp"}
HASH_STYLE = {".sh", ".toml"}
SUPPORTED = C_STYLE | HASH_STYLE | {".py"}

RUST_TOKENS = re.compile(
    r'(?P<comment>//|/\*)'
    r'|(?:br|cr|r)(?P<hashes>#*)".*?"(?P=hashes)'
    r'|"(?:\\.|[^"\\])*"'
    r"|'(?:\\u\{[^}]*\}|\\x[0-9a-fA-F]{2}|\\.|[^'\\\n])'",
    re.S,
)
C_TOKENS = re.compile(
    r'(?P<comment>//|/\*)'
    r'|"(?:\\.|[^"\\\n])*"'
    r"|'(?:\\.|[^'\\\n])'",
    re.S,
)


def scan_c_style(text, pattern):
    lines = []
    position = 0
    while match := pattern.search(text, position):
        position = match.end()
        if match.group("comment"):
            lines.append(text.count("\n", 0, match.start()) + 1)
            closer = "\n" if match.group("comment") == "//" else "*/"
            end = text.find(closer, position)
            if end < 0:
                break
            position = end + len(closer)
    return lines


def scan_hash_lines(text):
    return [
        number
        for number, line in enumerate(text.splitlines(), 1)
        if line.lstrip().startswith("#") and not line.startswith("#!/")
    ]


def scan_python(text):
    tokens = tokenize.generate_tokens(io.StringIO(text).readline)
    return [
        token.start[0]
        for token in tokens
        if token.type == tokenize.COMMENT
        and not (token.start == (1, 0) and token.string.startswith("#!"))
    ]


def scan(path):
    text = path.read_text(encoding="utf-8", errors="replace")
    if path.suffix == ".rs":
        return scan_c_style(text, RUST_TOKENS)
    if path.suffix in C_STYLE:
        return scan_c_style(text, C_TOKENS)
    if path.suffix == ".py":
        return scan_python(text)
    if path.suffix in HASH_STYLE:
        return scan_hash_lines(text)
    return []


def repository_files():
    command = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"]
    output = subprocess.run(command, capture_output=True, check=True).stdout
    return [Path(name) for name in output.decode("utf-8").split("\0") if name]


def main(arguments):
    paths = [Path(argument) for argument in arguments] or repository_files()
    found = 0
    for path in paths:
        if path.suffix not in SUPPORTED or not path.is_file():
            continue
        for line in scan(path):
            print(f"{path.as_posix()}:{line}: comment")
            found += 1
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
