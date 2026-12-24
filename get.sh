#!/bin/sh
# Puts the newest ascend for this machine into the folder it is run in: curl -fsSL .../get.sh | sh
set -eu
machine="$(uname -s) $(uname -m)"
case $machine in
"Linux x86_64" | "Linux aarch64") file=ascend-linux-$(uname -m) ;;
*)
	echo "There is no ascend for $machine. It runs on Linux, on x86-64 and 64-bit ARM." >&2
	exit 1
	;;
esac
curl -fL --progress-bar "https://github.com/Savid/nethack-ascend/releases/latest/download/$file" -o ascend.part
chmod +x ascend.part
mv ascend.part ascend
echo "Here it is. Start it with ./ascend"
