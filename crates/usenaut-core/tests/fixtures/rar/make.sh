#!/usr/bin/env bash
# Makes the RAR fixtures in this directory. Run once; the outputs are committed
# (P-1211-fixtures-from-unfree-tools-are-made-once-and-committed). `rar` is unfree and is
# never part of flake.nix: it runs through `nix shell --impure`. x86_64-linux and
# aarch64-darwin only.
#
# Payload `movie.mkv`: 262144 bytes, byte i is i % 251 (the fixture server's pattern), so the
# tests rebuild the same bytes. `small` below is its first 8192 bytes.
#
#   RAR 6.21 (github:NixOS/nixpkgs/nixos-23.11#rar; RAR 7 cannot make RAR4):
#     set4.rar set4.r00 set4.r01   RAR4, store, old volume names, 3 volumes
#     enc4.rar                     RAR4, small payload, headers encrypted (-hptest)
#     many4.rar many4.r00 .. many4.r03   RAR4, store, small payload, -v2000b, 5 volumes
#     comp4.rar                    RAR4, small payload, -m3 (compressed)
#   RAR 7.23 (nixpkgs#rar, 2026-12-11):
#     tryit.rar.movie.part1.rar .part2.rar .part3.rar   RAR5, store, new names, 3 volumes
#     single5.rar                  RAR5, store, one volume
#     comp5.part1.rar .part2.rar .part3.rar   RAR5, -m3, pseudo-random payload (seed 7), 3 volumes
#     enc5.rar                     RAR5, small payload, headers encrypted (-hptest)
#     encfile5.rar                 RAR5, small payload, file data encrypted, headers plain (-ptest)
#     many5.part1.rar .. many5.part5.rar   RAR5, store, small payload, -v2000b, 5 volumes
#     two5.rar                     RAR5, store, one volume, two files (movie.mkv, other.txt)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
rar7() { NIXPKGS_ALLOW_UNFREE=1 nix shell --impure nixpkgs#rar --command rar "$@"; }
rar6() { NIXPKGS_ALLOW_UNFREE=1 nix shell --impure github:NixOS/nixpkgs/nixos-23.11#rar --command rar "$@"; }

cd "$work"
python3 -I - <<'PY'
import random
pat = bytes(i % 251 for i in range(262144))
open("movie.mkv", "wb").write(pat)
open("small.mkv", "wb").write(pat[:8192])
open("random.mkv", "wb").write(random.Random(7).randbytes(262144))
open("other.txt", "wb").write(b"not a video\n")
PY

rm -f "$here"/*.rar "$here"/*.r0*
rar6 a -ma4 -m0 -vn -v100k -ep set4.rar movie.mkv
cp set4.rar set4.r00 set4.r01 "$here"/
mkdir s4 && cp small.mkv s4/movie.mkv
(cd s4 && rar6 a -ma4 -m0 -hptest -ep enc4.rar movie.mkv && cp enc4.rar "$here"/)

(cd s4 && rar6 a -ma4 -m0 -vn -v2000b -ep many4.rar movie.mkv && cp many4.rar many4.r0* "$here"/)
(cd s4 && rar7 a -ma5 -m0 -v2000b -ep many5.rar movie.mkv && cp many5.part*.rar "$here"/)
(cd s4 && rar6 a -ma4 -m3 -ep comp4.rar movie.mkv && cp comp4.rar "$here"/)

rar7 a -ma5 -m0 -v100k -ep tryit.rar.movie.rar movie.mkv
cp tryit.rar.movie.part*.rar "$here"/
rar7 a -ma5 -m0 -ep single5.rar movie.mkv
cp single5.rar "$here"/
mkdir c5 && cp random.mkv c5/movie.mkv
(cd c5 && rar7 a -ma5 -m3 -v100k -ep comp5.rar movie.mkv && cp comp5.part*.rar "$here"/)
(cd s4 && rar7 a -ma5 -m0 -hptest -ep enc5.rar movie.mkv && rar7 a -ma5 -m0 -ptest -ep encfile5.rar movie.mkv && cp enc5.rar encfile5.rar "$here"/)
mkdir t5 && cp small.mkv t5/movie.mkv && cp other.txt t5/
(cd t5 && rar7 a -ma5 -m0 -ep two5.rar movie.mkv other.txt && cp two5.rar "$here"/)
ls -l "$here"
