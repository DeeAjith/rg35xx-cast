"""Writes the licences of every library built into the apps: python3 notices.py > THIRD-PARTY.txt"""
import json, pathlib, subprocess, sys
m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked"]))
seen = {}
for p in sorted(m["packages"], key=lambda p: p["name"]):
    if not p["source"]: continue
    d = pathlib.Path(p["manifest_path"]).parent
    t = [f.read_text(errors="replace").strip() for f in sorted(d.iterdir()) if f.is_file() and f.name.lower().startswith(("license", "licence", "copying", "notice", "unlicense"))]
    if not t: print("no licence file in", p["name"], p["license"], file=sys.stderr)
    seen.setdefault("\n\n".join(t) or f"Licence: {p['license']}", []).append(f"{p['name']} {p['version']} ({p['license']}) {p['repository'] or ''}")
for t, ps in seen.items(): print("=" * 78, *ps, "-" * 78, t, "", sep="\n")
