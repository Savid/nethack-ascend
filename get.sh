#!/bin/sh
# Puts the newest ascend for this machine into the folder it is run in: curl -fsSL .../get.sh | sh
set -eu

fetch() {
	machine="$(uname -s) $(uname -m)"
	case $machine in
	"Linux x86_64" | "Linux aarch64" | "Darwin arm64" | "Darwin x86_64") file=ascend-$(uname -s)-$(uname -m) ;;
	*)
		echo "There is no ascend for $machine. It runs on Linux, on x86-64 and 64-bit ARM, and on Macs." >&2
		exit 1
		;;
	esac
	# The new one takes the place of the old only once it has run here.
	new=$(mktemp -d ./ascend.XXXXXX)
	trap 'rm -rf "$new"' EXIT
	trap 'exit 1' HUP INT TERM
	if curl -fL --progress-bar "https://github.com/Savid/nethack-ascend/releases/latest/download/$file" -o "$new/ascend" &&
		chmod +x "$new/ascend" && version=$("$new/ascend" --version) && [ -n "$version" ] && mv "$new/ascend" .; then
		echo "Here is $version. Start it with ./ascend"
		return
	fi
	echo "The newest ascend did not come, or does not run in this folder." >&2
	if [ -f ascend ]; then echo "The one that is here is still $(./ascend --version)" >&2; fi
	exit 1
}

# Nothing is done before all of this file is there.
fetch
