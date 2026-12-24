#!/bin/sh
# Puts the newest ascend for this machine into the folder it is run in: curl -fsSL .../get.sh | sh
set -eu
machine="$(uname -s) $(uname -m)"
case $machine in
"Linux x86_64" | "Linux aarch64" | "Darwin arm64" | "Darwin x86_64") file=ascend-$(uname -s)-$(uname -m) ;;
*)
	echo "There is no ascend for $machine. It runs on Linux, on x86-64 and 64-bit ARM, and on Macs." >&2
	exit 1
	;;
esac
if ! curl -fL --progress-bar "https://github.com/Savid/nethack-ascend/releases/latest/download/$file" -o ascend.part; then
	rm -f ascend.part
	if [ -e ascend ]; then echo "The newest ascend could not be fetched. The one that is here is still $(./ascend --version)" >&2; fi
	exit 1
fi
chmod +x ascend.part
mv ascend.part ascend
echo "Here is $(./ascend --version). Start it with ./ascend"
