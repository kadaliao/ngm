#!/bin/sh
# What a release ships, in dist/:
#   ngm-v<version>-macos-arm64.tar.gz  the binary, its licenses and NOTICE.md
#   x264-<revision>.tar.bz2            the source of the x264 linked into it
# The binary links libx264 (GPL-2.0-or-later) statically, so it goes out
# under the GPL, with x264's source beside it.
#
# The binary is signed with a Developer ID (SIGN_IDENTITY) and notarized,
# so that macOS runs it when it is downloaded with a browser too. Signing
# needs the login keychain: run this in a desktop session, not over SSH
# (codesign says errSecInternalComponent there). Notarizing takes an App
# Store Connect API key: NOTARY_KEY (the .p8 file), NOTARY_KEY_ID and
# NOTARY_ISSUER, read from ~/.appstoreconnect/notary.env when not set.
# NOTARIZE=0 only signs; don't release what that makes.
set -eu
cd "$(dirname "$0")/.."
identity=${SIGN_IDENTITY:-"Developer ID Application: Xingyi Liao (HMDAVG9B8J)"}
if [ "${NOTARIZE:-1}" != 0 ]; then
  if [ -z "${NOTARY_KEY:-}" ] && [ -f "$HOME/.appstoreconnect/notary.env" ]; then . "$HOME/.appstoreconnect/notary.env"; fi
  : "${NOTARY_KEY:?no notarization key: set NOTARY_KEY, NOTARY_KEY_ID and NOTARY_ISSUER, or NOTARIZE=0}"
  notary="--key $NOTARY_KEY --key-id $NOTARY_KEY_ID --issuer $NOTARY_ISSUER"
  xcrun notarytool history $notary >/dev/null || { echo "notarytool can't sign in with this key" >&2; exit 1; }
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
x264=${X264_PREFIX:-/opt/homebrew/opt/x264}
revision=$(brew info --json=v2 x264 | python3 -c 'import json, sys; f = json.load(sys.stdin)["formulae"][0]; print(f["urls"]["stable"]["revision"])')
x264_version=$(brew info --json=v2 x264 | python3 -c 'import json, sys; print(json.load(sys.stdin)["formulae"][0]["versions"]["stable"])')
name=ngm-v$version-macos-arm64
dist=dist; stage=$dist/$name
rm -rf "$stage"; mkdir -p "$stage"

# No debug info, and none of this machine's paths: panic messages carry
# the source paths of the crates, which are under $HOME. macOS 26 at
# least, as Homebrew's x264 is built for it.
MACOSX_DEPLOYMENT_TARGET=26.0 RUSTFLAGS="--remap-path-prefix=$HOME=~" CARGO_TARGET_DIR=target/dist \
CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=debuginfo X264_PREFIX=$x264 \
  cargo build --release --locked -p ngm
cp target/dist/release/ngm "$stage/"
if strings "$stage/ngm" | grep -q "$HOME"; then echo "the binary still holds $HOME" >&2; exit 1; fi

# Hardened runtime and a secure timestamp, which notarization asks for.
codesign --force --sign "$identity" --options runtime --timestamp --identifier ngm "$stage/ngm"
codesign --verify --strict "$stage/ngm"
"$stage/ngm" --version >/dev/null
if [ "${NOTARIZE:-1}" != 0 ]; then
  # A bare binary can't be stapled: macOS looks its ticket up when it is run.
  rm -f "$dist/notarize.zip"; ditto -c -k "$stage/ngm" "$dist/notarize.zip"
  xcrun notarytool submit "$dist/notarize.zip" $notary --wait --output-format json > "$dist/notarize.json"
  rm "$dist/notarize.zip"
  status=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["status"])' "$dist/notarize.json")
  if [ "$status" != Accepted ]; then echo "notarization: $status (xcrun notarytool log <id> for why; $dist/notarize.json)" >&2; exit 1; fi
fi

curl -fsSL -o "$dist/x264-$revision.tar.bz2" "https://code.videolan.org/videolan/x264/-/archive/$revision/x264-$revision.tar.bz2"
tar xjf "$dist/x264-$revision.tar.bz2" -O "x264-$revision/COPYING" > "$stage/COPYING.x264"
cp LICENSE-MIT LICENSE-APACHE "$stage/"

python3 - "$stage/NOTICE.md" "$version" "$x264_version" "$revision" <<'EOF'
import json, re, subprocess, sys
out, version, x264_version, revision = sys.argv[1:]
lines = [f"# ngm {version}", "",
         "ngm's own code is licensed under either of the Apache License, Version 2.0",
         "(LICENSE-APACHE) or the MIT license (LICENSE-MIT), at your option.", "",
         f"This binary links x264 {x264_version} (https://code.videolan.org/videolan/x264,",
         f"commit {revision}), which is licensed under the GNU General Public License,",
         "version 2 or later (COPYING.x264). The binary as a whole is therefore",
         "distributed under the GPL. x264's source is on the release page beside it",
         f"(x264-{revision}.tar.bz2).", "",
         "## React", "",
         "The runtime embeds React, react-reconciler and scheduler (MIT license).", ""]
seen = set()
for notice in re.findall(r"/\*\*\s*\n(\s*\* @license.*?)\*/", open("crates/ngm/src/script/runtime.js").read(), re.S):
    text = "\n".join(l.strip().lstrip("*").strip() for l in notice.splitlines()).strip()
    if text not in seen:
        seen.add(text); lines += ["```", text, "```", ""]
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "aarch64-apple-darwin"],
                                 capture_output=True, text=True, check=True).stdout)
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
packages = {p["id"]: p for p in meta["packages"]}
root = next(p["id"] for p in meta["packages"] if p["name"] == "ngm")
linked, todo = set(), [root]
while todo:   # what the binary links: normal dependencies, not build or dev ones
    for dep in nodes[todo.pop()]["deps"]:
        if any(k["kind"] is None for k in dep["dep_kinds"]) and dep["pkg"] not in linked:
            linked.add(dep["pkg"]); todo.append(dep["pkg"])
lines += ["## Rust crates", "", "| Crate | Version | License |", "|---|---|---|"]
for p in sorted((packages[i] for i in linked), key=lambda p: (p["name"], p["version"])):
    lines.append(f"| {p['name']} | {p['version']} | {p.get('license') or 'see its source'} |")
open(out, "w").write("\n".join(lines) + "\n")
EOF

tar -czf "$dist/$name.tar.gz" -C "$stage" ngm LICENSE-MIT LICENSE-APACHE COPYING.x264 NOTICE.md
shasum -a 256 "$dist/$name.tar.gz" "$dist/x264-$revision.tar.bz2"
