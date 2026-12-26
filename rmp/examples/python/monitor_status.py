"""The first program in docs/develop/python/getting-started.md: ask a service
of the rata install in $RATA for its status, by name.

    python monitor_status.py [SERVICE]

SERVICE is RATA_MONITOR if not given.
"""

# [doc: program]
import sys

from rata_rmp import Client, RmpError


def main(argv: list[str]) -> int:
    name = argv[1] if len(argv) > 1 else "RATA_MONITOR"
    try:
        # Host, port, TLS, and secret: from the settings `rata install` wrote.
        with Client.connect_service(name) as client:
            st = client.status()
    except RmpError as e:
        print(f"{name}: {e.message} ({e.code})", file=sys.stderr)
        return 1
    print(f"{name}: {st.level}  {st.summary}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
# [/doc]
