"""Fuzz the Python clients (rata.rmp, on the Rust client) against a hostile server.

    rmp-fuzz hostile --port P --seconds N &     (examples/rmp-fuzz.rs)
    python rmp/fuzz/client.py P N

Every attempt must end with a reply or an RmpError: any other exception,
or an attempt that doesn't end within 15 s, is a finding (exit status 1).
"""

import asyncio
import collections
import sys
import threading
import time
import traceback
from pathlib import Path

# The package, with its native module built in place (maturin develop in dev/python).
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "dev" / "python" / "python"))

from rata.rmp import AsyncClient, Client, ClientOptions, RmpError  # noqa: E402

SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"


def attempt(port: int, n: int) -> str:
    opts = ClientOptions("127.0.0.1", port, connect_timeout=2, request_timeout=2,
                         secret=SECRET if n % 3 == 0 else None)
    if n % 4 == 0:
        async def run() -> str:
            c = await AsyncClient.connect(opts)
            try:
                return (await c.request("echo", n)).status
            finally:
                await c.close()
        return asyncio.run(run())
    with Client.connect(opts) as c:
        return c.request("echo", n).status


def main() -> int:
    port, seconds = int(sys.argv[1]), float(sys.argv[2])
    end = time.time() + seconds
    outcomes: collections.Counter[str] = collections.Counter()
    found, n = 0, 0
    while time.time() < end:
        n += 1
        result: list[str] = []

        def run(n: int = n) -> None:
            try:
                result.append("reply " + attempt(port, n))
            except RmpError as e:
                result.append(e.code)
            except Exception:  # noqa: BLE001 - anything else is a finding
                result.append("FOUND " + traceback.format_exc())

        t = threading.Thread(target=run, daemon=True)
        t.start()
        t.join(15)
        if t.is_alive():
            found += 1
            print(f"FOUND python client: attempt {n} didn't end in 15 s", file=sys.stderr)
        elif result[0].startswith("FOUND"):
            found += 1
            print(f"FOUND python client, attempt {n}:\n{result[0][6:]}", file=sys.stderr)
        else:
            outcomes[result[0]] += 1
    print(f"python client: {n} attempts, {found} finding(s); outcomes: {dict(sorted(outcomes.items()))}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
