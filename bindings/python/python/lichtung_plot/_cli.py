"""Entry point for the shared native command-line implementation."""

import sys

from ._native import _cli_main


def main() -> int:
    return _cli_main(sys.argv[1:])
