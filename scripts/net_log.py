#!/usr/bin/env python3
"""Whether the feeds answered, from the requests a core logged (CHARTIZER_NET_LOG).

  scripts/net_log.py <log> [from line]     exit status 1 when most requests after that line got no answer
"""
import pathlib, sys


def unanswered(status):
    """No connection (-1, or curl's 0), asked too often, or the source's own fault. Any other status is an answer."""
    return status <= 0 or status == 429 or status >= 500


def outage(lines):
    """The last status that was no answer, when more than 3 in 10 of these requests got none; else None."""
    statuses = [int(line.split()[-2]) for line in lines]
    none = [s for s in statuses if unanswered(s)]
    return none[-1] if len(none) > 0.3 * len(statuses) else None


if __name__ == "__main__":
    log = pathlib.Path(sys.argv[1])
    since = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    sys.exit(not log.is_file() or outage(log.read_text().splitlines()[since:]) is not None)
