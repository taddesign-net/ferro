#!/usr/bin/env python3
"""CLA check for pull requests (ADR 0010).

Passes when the pull request's author is listed under "Exempt" in
docs/legal/CLA.md, or when the description (outside HTML comments) holds the
CLA line followed by the author's GitHub login. A bot author ("...[bot]")
passes with the login of the human responsible. Reads AUTHOR and BODY from
the environment. Exit 1 with a hint otherwise.
"""
import os
import re
import sys

LINE = "I have read the Ferro CLA (docs/legal/CLA.md) and I agree to it."
ORG = "taddesign-net"


def exempt(cla_text: str) -> list:
    """Logins listed under "## Exempt" in the CLA text."""
    tail = cla_text.split("## Exempt", 1)[-1]
    return re.findall(r"^- (\S+)\s*$", tail, re.M)


def signed_logins(body: str) -> list:
    """Logins named after the CLA line, HTML comments removed."""
    text = re.sub(r"<!--.*?-->", "", body or "", flags=re.S)
    pattern = re.escape(LINE) + r"\s*[-–—]\s*@?([A-Za-z0-9][A-Za-z0-9-]*)"
    return re.findall(pattern, text)


def ok(author: str, body: str, cla_text: str) -> bool:
    """Whether the pull request by `author` with description `body` passes."""
    if author.lower() in (e.lower() for e in exempt(cla_text)):
        return True
    logins = [s.lower() for s in signed_logins(body)]
    if author.endswith("[bot]"):
        return bool(logins)
    return author.lower() in logins


def main() -> int:
    here = os.path.dirname(os.path.abspath(__file__))
    path = os.path.join(here, "..", "docs", "legal", "CLA.md")
    with open(path, encoding="utf-8") as f:
        text = f.read()
    author = os.environ.get("AUTHOR", "")
    if ok(author, os.environ.get("BODY", ""), text):
        print(f"CLA ok for {author}")
        return 0
    print(f"Missing CLA line for {author} ({ORG}/ferro, docs/legal/CLA.md).")
    print("Add this line to the pull request description, with your own GitHub login:")
    print(f"{LINE} - {author or '<your GitHub login>'}")
    print("Thêm dòng trên vào mô tả pull request, với tên GitHub của bạn.")
    return 1


if __name__ == "__main__":
    sys.exit(main())
