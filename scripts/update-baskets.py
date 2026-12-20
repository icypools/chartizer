#!/usr/bin/env python3
"""Rewrites core/chartizer-core/src/baskets.txt: the S&P 500's members with their GICS sector (the Select Sector SPDR
funds, XLK and the others, hold the index's stocks of one sector each) and the Nasdaq-100's, from Wikipedia's tables.
Run it when an index changes: scripts/update-baskets.py, then cargo test -p chartizer-core baskets."""
import datetime, html, pathlib, re, urllib.request

SECTORS = {"Communication Services": "XLC", "Consumer Discretionary": "XLY", "Consumer Staples": "XLP", "Energy": "XLE", "Financials": "XLF",
           "Health Care": "XLV", "Industrials": "XLI", "Materials": "XLB", "Real Estate": "XLRE", "Information Technology": "XLK", "Utilities": "XLU"}


def page(title):
    req = urllib.request.Request(f"https://en.wikipedia.org/wiki/{title}", headers={"User-Agent": "chartizer-baskets/1.0"})
    return urllib.request.urlopen(req, timeout=30).read().decode()


def table(text, table_id):
    body = text[text.index(f'id="{table_id}"'):]
    body = body[:body.index("</table>")]
    rows = []
    for tr in re.findall(r"<tr[^>]*>(.*?)</tr>", body, re.S)[1:]:
        cells = [html.unescape(re.sub(r"<[^>]+>", "", c)).strip() for c in re.findall(r"<t[dh][^>]*>(.*?)</t[dh]>", tr, re.S)]
        if cells:
            rows.append(cells)
    return rows


sp = {r[0]: SECTORS[r[2]] for r in table(page("List_of_S%26P_500_companies"), "constituents")}
ndx_rows = table(page("List_of_NASDAQ-100_companies"), "constituents")
ndx = sorted({next(c for c in r if re.fullmatch(r"[A-Z.]{1,5}", c)) for r in ndx_rows} if ndx_rows and not re.fullmatch(r"[A-Z.]{1,5}", ndx_rows[0][0]) else {r[0] for r in ndx_rows})
assert 495 <= len(sp) <= 510 and 98 <= len(ndx) <= 104, (len(sp), len(ndx))
lines = [f"# {datetime.date.today()} (scripts/update-baskets.py). S&P 500: SYMBOL SECTOR-FUND; then ndx: the Nasdaq-100."]
lines += [f"{s} {f}" for s, f in sorted(sp.items())]
lines.append("ndx " + " ".join(ndx))
pathlib.Path(__file__).resolve().parent.parent.joinpath("core/chartizer-core/src/baskets.txt").write_text("\n".join(lines) + "\n")
print(len(sp), "S&P 500 members,", len(ndx), "Nasdaq-100 members")
