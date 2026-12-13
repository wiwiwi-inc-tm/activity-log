"""Install the checked-out toolchain on a GitHub-hosted runner."""

import os
import re
import shutil
import subprocess
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:
    raise SystemExit("Rust setup requires Python 3.11 or later.") from None


def output(*args):
    return subprocess.check_output(args, encoding="utf-8").strip()


def main():
    if shutil.which("rustup") is None:
        raise SystemExit("Rust setup requires rustup on PATH.")
    if "RUSTUP_TOOLCHAIN" in os.environ or Path("rust-toolchain").exists():
        raise SystemExit("An override would take precedence over rust-toolchain.toml.")
    toolchain = tomllib.loads(Path("rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]
    channel = toolchain["channel"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", channel):
        raise SystemExit("Pin an exact stable release in rust-toolchain.toml.")

    # A runner should have no directory overrides. Even a matching one can bypass
    # the file's component list. Rustup's override list is intended for people.
    settings = Path(output("rustup", "show", "home")) / "settings.toml"
    if settings.is_file() and tomllib.loads(settings.read_text(encoding="utf-8")).get("overrides"):
        raise SystemExit("Remove rustup directory overrides on the runner.")

    subprocess.run(["rustup", "toolchain", "install", "--no-self-update"], check=True)
    subprocess.run(["rustup", "--version"], check=True)
    compiler = output("rustc", "-Vv")
    print(compiler, flush=True)
    if f"release: {channel}" not in compiler.splitlines():
        raise SystemExit(f"Expected rustc {channel} from rust-toolchain.toml.")
    subprocess.run(["cargo", "-V"], check=True)
    subprocess.run(["rustfmt", "--version"], check=True)
    subprocess.run(["cargo", "clippy", "-V"], check=True)

    with Path(os.environ["GITHUB_ENV"]).open("a", encoding="utf-8") as env:
        if "CARGO_INCREMENTAL" not in os.environ:
            print("CARGO_INCREMENTAL=0", file=env)
        if "CARGO_TERM_COLOR" not in os.environ:
            print("CARGO_TERM_COLOR=always", file=env)


if __name__ == "__main__":
    main()
